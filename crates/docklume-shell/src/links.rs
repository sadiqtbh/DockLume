//! Docklume's public website and feedback address, shared by the dock menu
//! and the Settings app.

/// The project website.
pub const WEBSITE: &str = "https://www.docklume.click/";

/// The address for feedback and problem reports.
pub const FEEDBACK_EMAIL: &str = "hello@docklume.click";

/// A `mailto:` link to the feedback address with the subject and the app
/// version filled in, for the default mail client.
pub fn feedback_mailto(version: &str) -> String {
    let body = format!("\r\n\r\n---\r\nDocklume {version} (64-bit)");
    format!(
        "mailto:{FEEDBACK_EMAIL}?subject={}&body={}",
        encode(&format!("Docklume feedback (v{version})")),
        encode(&body)
    )
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
