//! A small Windows dialog that asks for one line of text, such as a profile's name.

use halcyon::util::{narrow, wide};
use halcyon::win::*;
use std::cell::RefCell;

thread_local! { static TEXT: RefCell<String> = const { RefCell::new(String::new()) }; }

const EDIT_ID: i32 = 100;

/// Asks for a line of text. None when canceled or left empty.
pub fn ask(owner: H, title: &str, question: &str, start: &str) -> Option<String> {
    TEXT.with(|t| *t.borrow_mut() = start.to_string());
    let t = template(title, question);
    let r = unsafe { DialogBoxIndirectParamW(GetModuleHandleW(std::ptr::null()), t.as_ptr() as *const u8, owner, proc, 0) };
    let text = TEXT.with(|t| t.borrow().trim().to_string());
    (r == 1 && !text.is_empty()).then_some(text)
}

unsafe extern "system" fn proc(h: H, msg: u32, w: usize, _l: isize) -> isize {
    const INIT: u32 = 0x110;
    const COMMAND: u32 = 0x111;
    const SET_SELECTION: u32 = 0xB1;
    const LIMIT: u32 = 0xC5;
    let edit = GetDlgItem(h, EDIT_ID);
    match msg {
        INIT => {
            SendMessageW(edit, LIMIT, 40, 0);
            let s = TEXT.with(|t| wide(&t.borrow()));
            SetWindowTextW(edit, s.as_ptr());
            SendMessageW(edit, SET_SELECTION, 0, -1);
            SetFocus(edit);
            0
        }
        COMMAND => {
            match w & 0xFFFF {
                1 => {
                    let mut buf = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
                    GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
                    TEXT.with(|t| *t.borrow_mut() = narrow(&buf));
                    EndDialog(h, 1);
                }
                2 => { EndDialog(h, 0); }
                _ => {}
            }
            1
        }
        _ => 0,
    }
}

/// The dialog's description in memory, in 16-bit words.
fn template(title: &str, question: &str) -> Vec<u16> {
    const CHILD: u32 = 0x4000_0000 | 0x1000_0000; // child, visible
    const TAB: u32 = 0x10000;
    let mut t: Vec<u16> = vec![];
    let dword = |t: &mut Vec<u16>, v: u32| { t.push(v as u16); t.push((v >> 16) as u16); };
    let text = |t: &mut Vec<u16>, s: &str| t.extend(wide(s));
    // DS_SETFONT | DS_MODALFRAME | DS_CENTER, WS_POPUP | WS_CAPTION | WS_SYSMENU
    dword(&mut t, 0x40 | 0x80 | 0x800 | 0x8000_0000 | 0xC0_0000 | 0x8_0000);
    dword(&mut t, 0);
    t.extend([4, 0, 0, 200, 58]); // items, place and size in dialog units
    t.extend([0, 0]); // no menu, the standard class
    text(&mut t, title);
    t.push(9);
    text(&mut t, "Segoe UI");
    let items: [(u32, [i16; 4], u16, u16, &str); 4] = [
        (0, [7, 7, 186, 9], 0xFFFF, 0x82, question),
        (0x80_0000 | TAB | 0x80, [7, 18, 186, 13], EDIT_ID as u16, 0x81, ""), // border, auto-scroll
        (TAB | 1, [89, 37, 50, 14], 1, 0x80, "OK"),
        (TAB, [143, 37, 50, 14], 2, 0x80, "Cancel"),
    ];
    for (style, r, id, class, s) in items {
        if t.len() % 2 == 1 { t.push(0); } // each item starts on 4 bytes
        dword(&mut t, CHILD | style);
        dword(&mut t, 0);
        t.extend(r.map(|v| v as u16));
        t.push(id);
        t.extend([0xFFFF, class]);
        text(&mut t, s);
        t.push(0); // no extra data
    }
    t
}
