//! A `file:` URL for a local path, for the system opener (`ctx.open_url`): the separators as `/`,
//! and every byte outside RFC 3986's unreserved set percent-encoded, the separators and a drive's
//! colon aside. Four places built this by hand before 2026-12-19, none of them escaping, so a path
//! holding `#`, `%` or `?` opened the wrong place (the browser read `#…` as a fragment).

use std::path::Path;

/// `file:///C:/Program%20Files/x%23y.png` for `C:\Program Files\x#y.png`; a UNC path's host goes
/// where RFC 8089 puts it (`file://server/share/f.png`); a POSIX path keeps its one leading slash
/// (`file:///home/u/f.png`).
pub(crate) fn file_url(p: &Path) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let text = p.to_string_lossy().replace('\\', "/");
    let (prefix, rest) = if let Some(unc) = text.strip_prefix("//") {
        ("file://", unc)
    } else {
        ("file:///", text.strip_prefix('/').unwrap_or(&text))
    };
    let mut out = String::with_capacity(prefix.len() + rest.len() + 8);
    out.push_str(prefix);
    for b in rest.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => out.push(b as char),
            _ => {
                out.push('%');
                out.push(HEX[usize::from(b >> 4)] as char);
                out.push(HEX[usize::from(b & 15)] as char);
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/unit/file_url/tests.rs"]
mod tests;
