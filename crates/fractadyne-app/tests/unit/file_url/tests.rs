use super::file_url;
use std::path::Path;

/// A Windows path: the drive's colon and the separators kept, a space and a `#` escaped (a bare
/// `#` made the browser take the rest for a fragment).
#[test]
fn a_windows_path_is_escaped_with_its_drive_kept() {
    assert_eq!(file_url(Path::new(r"C:\Program Files\x#y.png")), "file:///C:/Program%20Files/x%23y.png");
    assert_eq!(file_url(Path::new(r"C:\a%b?c&d.png")), "file:///C:/a%25b%3Fc%26d.png");
}

/// A POSIX path keeps one leading slash after the authority's two; non-ASCII goes as its UTF-8
/// bytes, percent-encoded.
#[test]
fn a_posix_path_and_non_ascii() {
    assert_eq!(file_url(Path::new("/home/u/f.png")), "file:///home/u/f.png");
    assert_eq!(file_url(Path::new("/home/u/\u{e4}.png")), "file:///home/u/%C3%A4.png");
}

/// A UNC path's server is the URL's host.
#[test]
fn a_unc_path_names_its_host() {
    assert_eq!(file_url(Path::new(r"\\server\share\f g.png")), "file://server/share/f%20g.png");
}
