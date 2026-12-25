//! Asks GitHub, now and then, whether a newer version is out. Nothing is downloaded or installed:
//! the window says so and links to the release.

use crate::{Msg, Tell};
use halcyon::util::{last_error, log, newer, wide};
use halcyon::win::*;

/// The name from before 4.0. GitHub leads it on to the new one, so it works before and after the page is renamed.
pub const REPO: &str = "cielblu3/Kraken-Control";

/// The page of a release.
pub fn page(tag: &str) -> String { format!("https://github.com/{REPO}/releases/tag/{tag}") }

/// Looks on another thread and reports a newer version, if any.
pub fn check(tell: Tell) {
    let _ = std::thread::Builder::new().name("Update check".into()).stack_size(256 * 1024).spawn(move || {
        // An alpha also hears of newer alphas; a release only of releases.
        let alpha = halcyon::VERSION.contains('-');
        let path = if alpha { format!("/repos/{REPO}/releases?per_page=5") } else { format!("/repos/{REPO}/releases/latest") };
        match get("api.github.com", &path) {
            Ok(body) => {
                let tag = first_text(&body, "tag_name").unwrap_or_default();
                if !tag.is_empty() && newer(&tag, halcyon::VERSION) { log(&format!("Update check: {tag} is out")); tell.send(Msg::Update(tag)); }
            }
            Err(e) => log(&format!("Update check: {e}")),
        }
    });
}

/// The first string value of a key in a JSON text.
fn first_text(json: &str, key: &str) -> Option<String> {
    let at = json.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = json[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

/// An HTTPS GET with Windows' own WinHTTP, which also follows the system's proxy.
fn get(server: &str, path: &str) -> Result<String, String> {
    const AUTOMATIC_PROXY: u32 = 4;
    const SECURE: u32 = 0x800000;
    const STATUS_NUMBER: u32 = 19 | 0x2000_0000;
    let fail = |what: &str| format!("{what} failed ({})", last_error());
    unsafe {
        let session = WinHttpOpen(wide(&format!("HalcyonControl/{}", halcyon::VERSION)).as_ptr(), AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0);
        if session == 0 { return Err(fail("Opening WinHTTP")); }
        WinHttpSetTimeouts(session, 10_000, 10_000, 10_000, 15_000);
        let connection = WinHttpConnect(session, wide(server).as_ptr(), 443, 0);
        let request = if connection == 0 { 0 } else { WinHttpOpenRequest(connection, wide("GET").as_ptr(), wide(path).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), SECURE) };
        let result = (|| {
            if request == 0 { return Err(fail("Connecting")); }
            let headers = wide("Accept: application/vnd.github+json\r\n");
            if WinHttpSendRequest(request, headers.as_ptr(), u32::MAX, std::ptr::null_mut(), 0, 0, 0) == 0 { return Err(fail("Sending")); }
            if WinHttpReceiveResponse(request, std::ptr::null_mut()) == 0 { return Err(fail("Receiving")); }
            let (mut status, mut len) = (0u32, 4u32);
            WinHttpQueryHeaders(request, STATUS_NUMBER, std::ptr::null(), &mut status as *mut u32 as Ptr, &mut len, std::ptr::null_mut());
            if status != 200 { return Err(format!("GitHub answered {status}")); }
            let mut body = vec![];
            let mut buf = vec![0u8; 16 * 1024];
            loop {
                let mut got = 0u32;
                if WinHttpReadData(request, buf.as_mut_ptr(), buf.len() as u32, &mut got) == 0 { return Err(fail("Reading")); }
                if got == 0 || body.len() > 4 << 20 { break; }
                body.extend_from_slice(&buf[..got as usize]);
            }
            Ok(String::from_utf8_lossy(&body).into_owned())
        })();
        for h in [request, connection, session] { if h != 0 { WinHttpCloseHandle(h); } }
        result
    }
}

/// Opens a web page in the default browser.
pub fn open_page(url: &str) {
    let (verb, file) = (wide("open"), wide(url));
    unsafe {
        let mut e: SHELLEXECUTEINFOW = std::mem::zeroed();
        e.size = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        e.verb = verb.as_ptr();
        e.file = file.as_ptr();
        e.show = 1;
        ShellExecuteExW(&mut e);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_tag() {
        assert_eq!(super::first_text(r#"[{"url":"x","tag_name" : "v2.6.0","name":"a"}]"#, "tag_name").as_deref(), Some("v2.6.0"));
        assert_eq!(super::first_text("{}", "tag_name"), None);
    }

    /// Needs the internet: a page on GitHub that was renamed long ago is still found by its old name.
    #[test]
    #[ignore]
    fn follows_a_renamed_page() {
        let body = super::get("api.github.com", "/repos/facebook/jest/releases/latest").unwrap();
        assert!(body.contains("github.com/jestjs/jest/") && super::first_text(&body, "tag_name").is_some());
    }
}
