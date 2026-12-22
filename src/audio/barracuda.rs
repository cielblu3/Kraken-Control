//! Tells whether a Razer Barracuda X is on, through its 2.4 GHz receiver.
//!
//! Observed on a real 054E receiver:
//! - It reports power changes by itself, as an event with item E3.
//! - With the headset on, a connection query is answered within 60 ms.
//! - With the headset off, the receiver acknowledges the query but no answer follows. There is no
//!   explicit "off" answer.
//! - After a quiet period the first query can be ignored completely, so a query without an
//!   acknowledgement says nothing.
//!
//! Written from a plain description of the messages and our own recording, without code from other projects.

use crate::hid::{Found, Reports};
use std::time::{Duration, Instant};

pub const VENDOR: u32 = 0x1532;
/// 054E is the receiver the recording is from. 0550 is said to speak the same way.
const PRODUCTS: [u32; 2] = [0x054E, 0x0550];
const USAGE_PAGE: u16 = 0xFF00;
/// Bytes in a report, both ways.
pub const LENGTH: usize = 64;
/// The register with the headset's connection.
const CONNECTION: u8 = 0x20;

pub fn is_receiver(f: &Found) -> bool { PRODUCTS.contains(&f.product) && f.usage.0 == USAGE_PAGE }

fn report(bytes: &[u8]) -> [u8; LENGTH] {
    let mut r = [0; LENGTH];
    r[..bytes.len()].copy_from_slice(bytes);
    r
}

/// Turns the receiver's temporary query mode on or off.
fn query_mode(on: bool) -> [u8; LENGTH] { report(&[0x02, 0x80, 0x07, 0, 0, 0x50, 0x41, 0x0E, 0, 0x02, 0xE1, on as u8]) }
fn ask_connection() -> [u8; LENGTH] { report(&[0x02, 0x80, 0x08, 0, 0, 0x50, 0x41, 0x08, 0, 0x03, CONNECTION]) }

/// What was heard. `event` comes by itself when the headset turns on or off, `answer` after a query,
/// and `ack` says the receiver accepted a change of query mode.
#[derive(Default, Debug, PartialEq)]
pub struct Heard { pub event: Option<bool>, pub answer: Option<bool>, pub ack: bool }

/// Reads a report's messages. Offset 1 gives the number of bytes in use; the rest is left over from
/// earlier reports and must not be read. Each message is "PI", a type, a counter, four bytes that look
/// like a clock, a two-byte length and the payload.
pub fn hear(r: &[u8]) -> Heard {
    let mut heard = Heard::default();
    if r.len() < 2 || r[0] != 0x02 { return heard; }
    let mut rest = &r[2..(2 + r[1] as usize).min(r.len())];
    let state = |v: u8| match v { 1 => Some(true), 0 => Some(false), _ => None };
    while rest.len() >= 10 && rest[..2] == *b"PI" {
        let size = 10 + u16::from_le_bytes([rest[8], rest[9]]) as usize;
        let Some(payload) = rest.get(10..size) else { break };
        match (rest[2], payload) {
            (0x0E, [0xE3, v]) => heard.event = state(*v).or(heard.event),
            (0x08, [CONNECTION, 0 | 1, _, v]) => heard.answer = state(*v).or(heard.answer),
            (0x01, [0x0E, ..]) => heard.ack = true,
            _ => {}
        }
        rest = &rest[size..];
    }
    heard
}

const ATTEMPTS: u32 = 5;
const ACK_WAIT: u64 = 100;
const ANSWER_WAIT: u64 = 500;
/// Events carry the changes; a query only catches one that was missed.
const RECHECK_ON: Duration = Duration::from_secs(60);
const RECHECK_OFF: Duration = Duration::from_secs(15);
const RECHECK_UNKNOWN: Duration = Duration::from_secs(2);

/// Follows the headset through its receiver.
pub struct Receiver { pipe: Box<dyn Reports>, state: Option<bool>, next_check: Instant }

impl Receiver {
    pub fn new(pipe: Box<dyn Reports>) -> Receiver { Receiver { pipe, state: None, next_check: Instant::now() } }

    /// Asks at the next poll rather than when it is due.
    pub fn check_soon(&mut self) { self.next_check = Instant::now(); }

    /// Whether the headset is on, or None while that is not clear. Listens for up to `ms`, and returns early on a change.
    pub fn poll(&mut self, ms: u64) -> Result<Option<bool>, String> {
        if Instant::now() >= self.next_check {
            if let Some(on) = self.check()? { self.state = Some(on); }
            self.schedule();
            return Ok(self.state);
        }
        let until = Instant::now() + Duration::from_millis(ms);
        while let Some(r) = self.next(until)? {
            if let Some(on) = hear(&r).event { self.state = Some(on); self.schedule(); break; }
        }
        Ok(self.state)
    }

    fn schedule(&mut self) {
        self.next_check = Instant::now() + match self.state { Some(true) => RECHECK_ON, Some(false) => RECHECK_OFF, None => RECHECK_UNKNOWN };
    }

    /// The next report that comes before then.
    fn next(&mut self, until: Instant) -> Result<Option<Vec<u8>>, String> {
        let left = until.saturating_duration_since(Instant::now()).as_millis() as u32;
        if left == 0 { Ok(None) } else { self.pipe.read(left) }
    }

    /// Asks until the result is clear. Silence counts as "off" only when the receiver acknowledged the
    /// query, several times in a row.
    fn check(&mut self) -> Result<Option<bool>, String> {
        let needed = if self.state == Some(true) { 3 } else { 2 };
        let mut silent = 0;
        for _ in 0..ATTEMPTS {
            let heard = self.ask()?;
            if let Some(on) = heard.event.or(heard.answer) { return Ok(Some(on)); }
            silent = if heard.ack { silent + 1 } else { 0 };
            if silent >= needed { return Ok(Some(false)); }
        }
        Ok(None)
    }

    fn ask(&mut self) -> Result<Heard, String> {
        let mut heard = Heard::default();
        let r = self.exchange(&mut heard);
        // Query mode is always left, also after an error.
        let left = self.pipe.write(&query_mode(false));
        r.and(left).map(|_| heard)
    }

    fn exchange(&mut self, heard: &mut Heard) -> Result<(), String> {
        // Reports that were already waiting: an old answer means nothing now, but an event still does.
        for _ in 0..256 {
            let Some(r) = self.pipe.read(1)? else { break };
            heard.event = hear(&r).event.or(heard.event);
        }
        self.pipe.write(&query_mode(true))?;
        self.listen(ACK_WAIT, heard, |h| h.ack)?;
        self.pipe.write(&ask_connection())?;
        self.listen(ANSWER_WAIT, heard, |h| h.answer.is_some())
    }

    fn listen(&mut self, ms: u64, heard: &mut Heard, done: impl Fn(&Heard) -> bool) -> Result<(), String> {
        let until = Instant::now() + Duration::from_millis(ms);
        while !done(heard) {
            let Some(r) = self.next(until)? else { break };
            let h = hear(&r);
            *heard = Heard { event: h.event.or(heard.event), answer: h.answer.or(heard.answer), ack: heard.ack || h.ack };
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    // Reports recorded from a 054E receiver on 2026-12-22.
    const EVENT_ON: &str = "02 1A 50 49 0E D6 00 00 00 00 02 00 E3 01 50 49 11 D7 CD 0F 2C 00 04 00 04 01 00 32 32 50 49 01 C0 71 E6 00 00 03 00 11 B0 19";
    const EVENT_OFF: &str = "02 0C 50 49 0E DA 00 00 00 00 02 00 E3 00 00 01 11 D7 CD 0F 2C 00 04 00 04 01 00 32 32 50 49 01 C0 71 E6 00 00 03 00 11 B0 19";
    const AFTER_OFF: &str = "02 0E 50 49 11 DB 41 43 2C 00 04 00 04 00 00 32 11 D7 CD 0F 2C 00 04 00 04 01 00 32 32 50 49 01 C0 71 E6 00 00 03 00 11 B0 19";
    const ACK: &str = "02 0D 50 49 01 C0 5E 33 2C 00 03 00 0E 80 00 49 11 D7 CD 0F 2C 00 04 00 04 01 00 32 32 50 49 01 C0 71 E6 00 00 03 00 11 B0 19";
    const ANSWER_ON: &str = "02 0E 50 49 08 D8 CC 2C 00 00 04 00 20 01 01 01 11 D7 CD 0F 2C 00 04 00 04 01 00 32 32 50 49 01 C0 71 E6 00 00 03 00 11 B0 19";

    fn frame(hex: &str) -> Vec<u8> {
        let mut f: Vec<u8> = hex.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        f.resize(LENGTH, 0);
        f
    }

    /// Behaves like the recorded receiver. `ignore`: queries to ignore completely; `lose`: answers to lose.
    #[derive(Default)]
    struct State { on: bool, ignore: u32, lose: u32, queue: VecDeque<Vec<u8>>, asking: bool }
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<State>>);

    impl Reports for Fake {
        fn write(&mut self, r: &[u8]) -> Result<(), String> {
            assert_eq!(r.len(), LENGTH);
            let mut s = self.0.lock().unwrap();
            if r[7] == 0x0E {
                s.asking = r[11] == 1;
                if s.asking && s.ignore == 0 { s.queue.push_back(frame(ACK)); }
            } else if s.ignore > 0 { s.ignore -= 1; }
            else if s.lose > 0 { s.lose -= 1; }
            else if s.on { s.queue.push_back(frame(ANSWER_ON)); }
            Ok(())
        }
        fn read(&mut self, ms: u32) -> Result<Option<Vec<u8>>, String> {
            let r = self.0.lock().unwrap().queue.pop_front();
            if r.is_none() { std::thread::sleep(Duration::from_millis(ms.min(2) as u64)); }
            Ok(r)
        }
        fn flush(&mut self) { panic!("this would lose events") }
    }

    fn start(s: State) -> (Fake, Receiver) { let f = Fake(Arc::new(Mutex::new(s))); (f.clone(), Receiver::new(Box::new(f))) }

    #[test]
    fn reads_the_recorded_reports() {
        assert_eq!(hear(&frame(EVENT_ON)), Heard { event: Some(true), ..Default::default() });
        assert_eq!(hear(&frame(EVENT_OFF)), Heard { event: Some(false), ..Default::default() });
        assert_eq!(hear(&frame(AFTER_OFF)), Heard::default());
        assert_eq!(hear(&frame(ACK)), Heard { ack: true, ..Default::default() });
        assert_eq!(hear(&frame(ANSWER_ON)), Heard { answer: Some(true), ..Default::default() });
        // Leftover and broken bytes.
        let mut f = frame(EVENT_ON);
        f[1] = 0;
        assert_eq!(hear(&f), Heard::default());
        (f[1], f[10]) = (0xFF, 0xFF);
        assert_eq!(hear(&f), Heard::default());
        assert_eq!(hear(&[2]), Heard::default());
    }

    #[test]
    fn finds_the_state_at_start_despite_an_ignored_query() {
        for on in [true, false] {
            let (f, mut r) = start(State { on, ignore: 1, ..Default::default() });
            assert_eq!(r.poll(5), Ok(Some(on)));
            assert!(!f.0.lock().unwrap().asking, "query mode must be left");
        }
    }

    #[test]
    fn follows_the_recorded_events() {
        let (f, mut r) = start(State::default());
        assert_eq!(r.poll(5), Ok(Some(false)));
        f.0.lock().unwrap().queue.push_back(frame(EVENT_ON));
        assert_eq!(r.poll(5), Ok(Some(true)));
        assert_eq!(r.poll(5), Ok(Some(true)));
        f.0.lock().unwrap().queue.extend([frame(EVENT_OFF), frame(AFTER_OFF)]);
        assert_eq!(r.poll(5), Ok(Some(false)));
        assert_eq!(r.poll(5), Ok(Some(false)));
    }

    #[test]
    fn silence_is_not_always_off() {
        let (_, mut r) = start(State { ignore: 1000, ..Default::default() });
        assert_eq!(r.poll(5), Ok(None), "no acknowledgement says nothing");
        let (f, mut r) = start(State { on: true, ..Default::default() });
        assert_eq!(r.poll(5), Ok(Some(true)));
        f.0.lock().unwrap().lose = 2;
        r.check_soon();
        assert_eq!(r.poll(5), Ok(Some(true)), "two lost answers do not turn it off");
    }

    #[test]
    fn an_event_waiting_before_a_check_counts() {
        let (f, mut r) = start(State { on: true, ..Default::default() });
        r.poll(5).unwrap();
        { let mut s = f.0.lock().unwrap(); s.on = false; s.queue.push_back(frame(EVENT_OFF)); }
        r.check_soon();
        assert_eq!(r.poll(5), Ok(Some(false)));
    }
}
