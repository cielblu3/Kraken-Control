//! Makes a Razer Barracuda X the default sound device when it turns on, and goes back to the one
//! before when it turns off. Windows lists the headset for as long as its receiver is plugged in, so
//! the receiver has to be asked.
//!
//! The thread here waits for orders while switching is off: it opens and asks nothing.

pub mod barracuda;
pub mod sounds;

use crate::util::log;
use sounds::{Endpoint, Flow, Sounds};
use std::sync::mpsc::{channel, Receiver as Inbox, RecvTimeoutError, Sender, TryRecvError};
use std::time::Duration;

/// Part of the headset's name in Windows' sound settings.
const HEADSET: &str = "barracuda";

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Options { pub on: bool, pub back: bool, pub microphone: bool }

/// The default devices from before the headset took over: output and microphone.
pub type Before = [Option<String>; 2];

#[derive(Clone, Debug, PartialEq, Default)]
pub struct State {
    pub receiver: bool,
    /// Whether the headset is on, None while that is not clear.
    pub on: Option<bool>,
    /// The name of the device that sound goes to.
    pub output: Option<String>,
    pub problem: Option<String>,
    pub before: Before,
}

pub enum Order { Set(Options), UseHeadset, /** Something was plugged in or out, or the PC woke up. */ Look, Stop }

pub enum Reading { NoReceiver, Unclear, Is(bool) }

/// Where the headset's state comes from, real or simulated.
pub trait Source: Send {
    /// Takes up to about `ms`, or a few seconds while the receiver is asked. Returns early on a change.
    fn read(&mut self, ms: u64) -> Reading;
    /// Asks anew.
    fn again(&mut self) {}
    /// Lets go of the receiver.
    fn close(&mut self) {}
}

#[derive(Default)]
pub struct Usb(Option<barracuda::Receiver>);

impl Source for Usb {
    fn read(&mut self, ms: u64) -> Reading {
        if self.0.is_none() {
            let Some(f) = crate::hid::find(barracuda::VENDOR).into_iter().find(barracuda::is_receiver) else { return Reading::NoReceiver };
            match crate::hid::Hid::open(&f.path).and_then(|h| if h.lengths().1 >= barracuda::LENGTH { Ok(h) } else { Err("its reports are too short".into()) }) {
                Ok(h) => { log(&format!("Headset receiver 1532:{:04x} found", f.product)); self.0 = Some(barracuda::Receiver::new(Box::new(h))); }
                Err(e) => { log(&format!("Headset receiver 1532:{:04x}: {e}", f.product)); std::thread::sleep(Duration::from_millis(ms)); return Reading::Unclear; }
            }
        }
        match self.0.as_mut().map(|r| r.poll(ms)) {
            Some(Ok(Some(on))) => Reading::Is(on),
            Some(Ok(None)) => Reading::Unclear,
            // Unplugged, or moved to another port.
            _ => { self.0 = None; std::thread::sleep(Duration::from_millis(ms)); Reading::Unclear }
        }
    }
    fn again(&mut self) { if let Some(r) = &mut self.0 { r.check_soon(); } }
    fn close(&mut self) { self.0 = None; }
}

/// What to do about one kind of device, output or microphone, now that the headset is on or off.
#[derive(Debug, PartialEq)]
pub enum Step { Nothing, Switch(String), /** On, but Windows does not list it yet. */ Wait }

/// `before` is the default from before the headset, brought up to date here.
pub fn step(on: bool, list: &[Endpoint], default: Option<&str>, before: &mut Option<String>, back: bool) -> Step {
    let headset = find(list).map(|e| e.id.as_str());
    if on && headset.is_none() { return Step::Wait; }
    if default.is_some() && default != headset { *before = default.map(String::from); }
    match (headset, &*before) {
        (Some(h), _) if on && default != Some(h) => Step::Switch(h.into()),
        // Only from the headset: another device picked by hand meanwhile stays.
        (Some(h), Some(b)) if !on && back && default == Some(h) && list.iter().any(|e| e.id == *b) => Step::Switch(b.clone()),
        _ => Step::Nothing,
    }
}

fn find(list: &[Endpoint]) -> Option<&Endpoint> { list.iter().find(|e| e.name.to_lowercase().contains(HEADSET)) }

pub struct Audio { orders: Sender<Order>, thread: Option<std::thread::JoinHandle<()>> }

impl Audio {
    pub fn start(source: Box<dyn Source>, sounds: Box<dyn Sounds>, before: Before, tell: impl Fn(State) + Send + 'static) -> Audio {
        let (orders, inbox) = channel();
        let thread = std::thread::spawn(move || {
            let mut r = Run { source, sounds, options: Options::default(), last: [None; 2], state: State { before, ..Default::default() } };
            r.sounds.begin();
            r.go(&inbox, &tell);
        });
        Audio { orders, thread: Some(thread) }
    }
    pub fn send(&self, o: Order) { let _ = self.orders.send(o); }
}

/// Waits for a query that is under way, so the receiver is not left in its query mode.
impl Drop for Audio { fn drop(&mut self) { self.send(Order::Stop); if let Some(t) = self.thread.take() { let _ = t.join(); } } }

const FLOWS: [Flow; 2] = [Flow::Output, Flow::Microphone];
const ROUND: u64 = 400;

struct Run {
    source: Box<dyn Source>,
    sounds: Box<dyn Sounds>,
    options: Options,
    /// What the output and the microphone were last switched for. None when that is still to be done.
    last: [Option<bool>; 2],
    state: State,
}

impl Run {
    fn go(&mut self, inbox: &Inbox<Order>, tell: &impl Fn(State)) {
        let mut told = None;
        loop {
            // Off: nothing to do until an order comes. Without a receiver: a look now and then.
            let wait = if !self.options.on { None } else if self.state.receiver || told.is_none() { Some(0) } else { Some(5000) };
            let order = match wait {
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(0) => inbox.try_recv().map_err(|e| if e == TryRecvError::Empty { RecvTimeoutError::Timeout } else { RecvTimeoutError::Disconnected }),
                Some(ms) => inbox.recv_timeout(Duration::from_millis(ms)),
            };
            match order {
                Ok(Order::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Order::Set(o)) => {
                    if o.on != self.options.on { self.last = [None; 2]; }
                    if o.microphone && !self.options.microphone { self.last[1] = None; }
                    self.options = o;
                    if !o.on {
                        self.source.close();
                        self.state = State { before: self.state.before.clone(), ..Default::default() };
                        told = None;
                        tell(self.state.clone());
                        continue;
                    }
                }
                Ok(Order::UseHeadset) => self.use_headset(),
                Ok(Order::Look) => self.source.again(),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if self.options.on { self.look(); }
            if told.as_ref() != Some(&self.state) { tell(self.state.clone()); told = Some(self.state.clone()); }
        }
    }

    /// Reads the headset's state, and switches when it is a new one.
    fn look(&mut self) {
        let (on, receiver) = match self.source.read(ROUND) {
            Reading::NoReceiver => (None, false),
            Reading::Unclear => (None, true),
            Reading::Is(on) => (Some(on), true),
        };
        // Windows picks another device once the headset is gone, so the next state counts as a new one.
        if !receiver { self.last = [None; 2]; }
        let changed = (on, receiver) != (self.state.on, self.state.receiver);
        (self.state.on, self.state.receiver) = (on, receiver);
        if let Some(on) = on {
            if self.last[0] != Some(on) || (self.options.microphone && self.last[1] != Some(on)) {
                self.state.problem = None;
                self.follow(0, on);
                if self.options.microphone { self.follow(1, on); }
                self.name_output();
                return;
            }
        }
        if changed { self.name_output(); }
    }

    fn follow(&mut self, i: usize, on: bool) {
        if self.last[i] == Some(on) { return; }
        let list = match self.sounds.active(FLOWS[i]) { Ok(l) => l, Err(e) => { self.state.problem = Some(e); return; } };
        let default = self.sounds.default_id(FLOWS[i]);
        match step(on, &list, default.as_deref(), &mut self.state.before[i], self.options.back) {
            // The microphone may be turned off in Windows, which is no problem worth a word.
            Step::Wait => { if i == 0 { self.state.problem = Some("The headset is on, but Windows does not list it as a sound device yet.".into()); } return; }
            Step::Nothing => {}
            Step::Switch(id) => {
                if let Err(e) = self.sounds.set_default(&id) {
                    self.state.problem = Some(format!("The sound could not be switched. {e}"));
                    log(&format!("Sound could not be switched: {e}"));
                    return;
                }
                log(&format!("Headset {}: {} switched", if on { "on" } else { "off" }, if i == 0 { "sound" } else { "microphone" }));
            }
        }
        self.last[i] = Some(on);
    }

    /// Switches to the headset because somebody asked, whether it is on or not.
    fn use_headset(&mut self) {
        self.state.problem = None;
        for i in 0..if self.options.microphone { 2 } else { 1 } {
            let list = self.sounds.active(FLOWS[i]).unwrap_or_default();
            let default = self.sounds.default_id(FLOWS[i]);
            match step(true, &list, default.as_deref(), &mut self.state.before[i], false) {
                Step::Switch(id) => if let Err(e) = self.sounds.set_default(&id) { self.state.problem = Some(format!("The sound could not be switched. {e}")); },
                Step::Wait if i == 0 => self.state.problem = Some("Windows does not list a Barracuda as a sound device.".into()),
                _ => {}
            }
        }
        self.name_output();
    }

    fn name_output(&mut self) {
        let id = self.sounds.default_id(Flow::Output);
        self.state.output = id.and_then(|id| self.sounds.active(Flow::Output).ok()?.into_iter().find(|e| e.id == id)).map(|e| e.name);
    }
}

// ---- simulated --------------------------------------------------------------------

/// A headset and the PC's sound devices, for the demo and tests. In the demo it turns on and off by itself.
#[derive(Clone, Default)]
pub struct Sim { pub state: std::sync::Arc<std::sync::Mutex<SimState>>, pub by_itself: bool }

pub struct SimState { pub on: bool, pub plugged: bool, pub listed: bool, pub refuse: bool, pub default: [String; 2], pub reads: usize }
impl Default for SimState { fn default() -> Self { SimState { on: false, plugged: true, listed: true, refuse: false, default: ["speakers".into(), "mic".into()], reads: 0 } } }

impl Source for Sim {
    fn read(&mut self, ms: u64) -> Reading {
        std::thread::sleep(Duration::from_millis(ms.min(if self.by_itself { ms } else { 5 })));
        let mut s = self.state.lock().unwrap();
        s.reads += 1;
        if self.by_itself { s.on = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() % 24 < 14; }
        if s.plugged { Reading::Is(s.on) } else { Reading::NoReceiver }
    }
}

impl Sounds for Sim {
    fn active(&self, flow: Flow) -> Result<Vec<Endpoint>, String> {
        let e = |id: &str, name: &str| Endpoint { id: id.into(), name: name.into() };
        let mut v = match flow {
            Flow::Output => vec![e("speakers", "Speakers (Realtek USB Audio)"), e("headset", "Speakers (Razer Barracuda X)")],
            Flow::Microphone => vec![e("mic", "Microphone (USB Microphone)"), e("headset mic", "Microphone (Razer Barracuda X)")],
        };
        if !self.state.lock().unwrap().listed { v.pop(); }
        Ok(v)
    }
    fn default_id(&self, flow: Flow) -> Option<String> { Some(self.state.lock().unwrap().default[flow as usize].clone()) }
    fn set_default(&mut self, id: &str) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        if s.refuse { return Err("Refused.".into()); }
        s.default[id.contains("mic") as usize] = id.into();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    const ALL: Options = Options { on: true, back: true, microphone: false };

    fn start(before: Before, s: SimState) -> (Sim, Audio, Arc<Mutex<Vec<State>>>) {
        let sim = Sim { state: Arc::new(Mutex::new(s)), by_itself: false };
        let news = Arc::new(Mutex::new(vec![]));
        let n = news.clone();
        (sim.clone(), Audio::start(Box::new(sim.clone()), Box::new(sim), before, move |s| n.lock().unwrap().push(s)), news)
    }
    fn wait(what: &str, f: impl Fn() -> bool) {
        for _ in 0..400 { if f() { return; } std::thread::sleep(Duration::from_millis(5)); }
        panic!("{what}");
    }
    fn settle() { std::thread::sleep(Duration::from_millis(80)); }
    fn defaults(s: &Sim) -> [String; 2] { s.state.lock().unwrap().default.clone() }
    fn set(s: &Sim, f: impl FnOnce(&mut SimState)) { f(&mut s.state.lock().unwrap()) }

    #[test]
    fn switches_and_goes_back() {
        let (s, a, news) = start([None, None], SimState::default());
        settle();
        assert_eq!(s.state.lock().unwrap().reads, 0, "asks nothing while it is off");
        a.send(Order::Set(ALL));
        settle();
        assert_eq!(defaults(&s)[0], "speakers");
        set(&s, |s| s.on = true);
        wait("switches", || defaults(&s)[0] == "headset");
        wait("tells", || news.lock().unwrap().last().is_some_and(|n| n.on == Some(true) && n.output.as_deref() == Some("Speakers (Razer Barracuda X)") && n.before[0].as_deref() == Some("speakers")));
        assert_eq!(defaults(&s)[1], "mic", "the microphone is left alone unless asked for");
        set(&s, |s| s.on = false);
        wait("goes back", || defaults(&s)[0] == "speakers");
        a.send(Order::Set(Options::default()));
        settle();
        let n = s.state.lock().unwrap().reads;
        set(&s, |s| s.on = true);
        settle();
        assert_eq!(s.state.lock().unwrap().reads, n, "off again");
        assert_eq!(defaults(&s)[0], "speakers");
    }

    #[test]
    fn leaves_a_choice_made_by_hand() {
        let (s, a, _) = start([None, None], SimState { on: true, ..Default::default() });
        a.send(Order::Set(ALL));
        wait("on at the start", || defaults(&s)[0] == "headset");
        set(&s, |s| s.default[0] = "tv".into());
        settle();
        assert_eq!(defaults(&s)[0], "tv");
        set(&s, |s| s.on = false);
        settle();
        assert_eq!(defaults(&s)[0], "tv");
    }

    #[test]
    fn microphone_and_problems() {
        let (s, a, news) = start([None, None], SimState { on: true, listed: false, ..Default::default() });
        a.send(Order::Set(ALL));
        wait("says it waits", || news.lock().unwrap().last().is_some_and(|n| n.problem.is_some()));
        set(&s, |s| { s.listed = true; s.refuse = true; });
        settle();
        assert_eq!(defaults(&s)[0], "speakers");
        set(&s, |s| s.refuse = false);
        wait("tries again", || defaults(&s)[0] == "headset");
        wait("the problem is over", || news.lock().unwrap().last().is_some_and(|n| n.problem.is_none()));
        a.send(Order::Set(Options { microphone: true, ..ALL }));
        wait("the microphone follows at once", || defaults(&s)[1] == "headset mic");
        set(&s, |s| s.on = false);
        wait("both go back", || defaults(&s) == ["speakers", "mic"]);
        a.send(Order::UseHeadset);
        wait("by hand", || defaults(&s) == ["headset", "headset mic"]);
    }

    #[test]
    fn goes_back_after_a_restart_and_waits_for_a_receiver() {
        let (s, a, news) = start([Some("speakers".into()), None], SimState { default: ["headset".into(), "mic".into()], ..Default::default() });
        a.send(Order::Set(ALL));
        wait("goes back to the one from before", || defaults(&s)[0] == "speakers");
        set(&s, |s| s.plugged = false);
        wait("tells", || news.lock().unwrap().last().is_some_and(|n| !n.receiver && n.on.is_none()));
        set(&s, |s| { s.plugged = true; s.on = true; });
        a.send(Order::Look);
        wait("back at once when something is plugged in", || defaults(&s)[0] == "headset");
    }

    #[test]
    fn does_not_go_back_to_a_missing_device() {
        let list = [Endpoint { id: "h".into(), name: "Speakers (Razer Barracuda X)".into() }];
        assert_eq!(step(false, &list, Some("h"), &mut Some("gone".into()), true), Step::Nothing);
        assert_eq!(step(false, &list, Some("h"), &mut None, true), Step::Nothing);
    }
}
