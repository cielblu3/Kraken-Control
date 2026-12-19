use crate::draw::{clock_text, shown, Clock};
use crate::json::Json;
use crate::model::{self, Layout};
use crate::{Fonts, NoMedia, Pixmap, Renderer};

#[test]
fn json_round_trip() {
    let t = r#"{"a":[1,2.5,-3e2,true,null],"b":"x\"\u00e9\ud83d\ude00\n"}"#;
    let j = Json::parse(t).unwrap();
    assert_eq!(Json::parse(&j.write()).unwrap(), j);
    assert_eq!(j.get("b").and_then(Json::as_str), Some("x\"é😀\n"));
    assert!(Json::parse("{\"a\":").is_err());
}

#[test]
fn layouts_are_cleaned_up() {
    let l = Layout::parse(r#"{"version":3,"name":"  T ","elements":[{"type":"sensor","x":9,"color":"red","weight":"700"},{"type":"nope"},{"type":"gauge","style":"none","size":0.5}]}"#).unwrap();
    assert_eq!(l.name, "T");
    assert_eq!(l.elements.len(), 2);
    assert_eq!(l.elements[0].n("x"), 1.5);
    assert_eq!(l.elements[0].s("color"), "#ffffff");
    assert_eq!(l.elements[0].n("weight"), 700.0);
    assert_eq!(l.elements[1].kind, "sensor");
    // Version 1 and 2 gauges had the ring's size; version 3 has the digits'.
    let old = Layout::parse(r#"{"elements":[{"type":"gauge","style":"arc","size":1}]}"#).unwrap();
    assert!((old.elements[0].n("size") - 0.27).abs() < 1e-9);
    // Written and read again, a layout stays the same.
    let again = Layout::parse(&l.to_json().write()).unwrap();
    assert_eq!(again, l);
}

#[test]
fn every_starter_draws() {
    let mut r = Renderer::new(Fonts::new());
    r.demo_readings();
    for (k, _) in model::STARTERS {
        for (w, h) in [(640, 640), (480, 854), (854, 480)] {
            let l = model::starter(k, w as f64, h as f64);
            let mut p = Pixmap::new(w, h).unwrap();
            r.draw(&l, &mut p, &mut NoMedia, Clock::default());
        }
    }
}

#[test]
fn text_of_readings_and_clocks() {
    assert_eq!(shown(Some(61.6), "cpu.temp", "C", 0, true), "62°");
    assert_eq!(shown(Some(20.0), "cpu.temp", "F", 0, true), "68°F");
    assert_eq!(shown(None, "cpu.temp", "C", 0, true), "--°");
    assert_eq!(shown(Some(1234.0), "pump", "C", 0, true), "1234 rpm");
    assert_eq!(shown(Some(-0.2), "cpu.load", "C", 0, true), "0%");
    let c = Clock { year: 2026, month: 12, day: 9, weekday: 3, hour: 0, minute: 7, second: 5 };
    assert_eq!(clock_text("HH:mm:ss h a dddd ddd d MMMM MMM MM yy 'at' x", &c), "00:07:05 12 AM Wednesday Wed 9 December Dec 12 26 at x");
}
