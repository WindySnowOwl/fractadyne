//! The main thread's stack reserve as the self-test reads it from an exe's header.

use super::{exe_param, stack_reserve};
use std::path::Path;

/// A PE32+ header with `reserve` as its stack reserve, the PE header at 0x80.
fn header(reserve: u64) -> Vec<u8> {
    let mut h = vec![0u8; 4096];
    h[0..2].copy_from_slice(b"MZ");
    h[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    h[0x80..0x84].copy_from_slice(b"PE\0\0");
    let opt = 0x80 + 24;
    h[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes());
    h[opt + 72..opt + 80].copy_from_slice(&reserve.to_le_bytes());
    h
}

/// The linker's default and the build's reserve read back; a file that is not a PE32+ image, or
/// is cut short, reads as nothing.
#[test]
fn the_reserve_reads_back_from_a_header() {
    assert_eq!(stack_reserve(&header(1 << 20)), Some(1 << 20));
    assert_eq!(stack_reserve(&header(16 << 20)), Some(16 << 20));
    let mut not_pe = header(16 << 20);
    not_pe[0x80] = b'X';
    assert_eq!(stack_reserve(&not_pe), None);
    let mut pe32 = header(16 << 20);
    pe32[0x80 + 24] = 0x0b;
    pe32[0x80 + 25] = 0x01;
    assert_eq!(stack_reserve(&pe32), None);
    assert_eq!(stack_reserve(&header(16 << 20)[..0x80 + 24 + 40]), None);
    assert_eq!(stack_reserve(&[]), None);
}

/// The row names no home folder (the report is committed): the home becomes `~`, and with no home
/// known only the file name is shown, never the path as it is.
#[test]
fn the_row_names_no_home_folder() {
    // Forward slashes, which every platform's `Path` splits (the check itself runs on Windows only).
    let exe = Path::new("C:/Users/someone/Documents/Fd/target/release/fractadyne.exe");
    let row = exe_param(Some(exe), Some("C:/Users/someone"));
    assert_eq!(
        row,
        "this exe's header (~/Documents/Fd/target/release/fractadyne.exe)"
    );
    assert!(!row.contains("someone"), "{row}");
    // The home given as Windows writes it still matches the path's other separator.
    assert!(!exe_param(Some(exe), Some(r"C:\Users\someone")).contains("someone"));
    // Another account's home is not this path's: the path stays (it names no home of this machine).
    assert!(exe_param(Some(exe), Some("C:/Users/other")).contains("/someone/"));
    assert_eq!(
        exe_param(Some(exe), None),
        "this exe's header (fractadyne.exe)"
    );
    assert_eq!(
        exe_param(None, Some("C:/Users/someone")),
        "this exe's header (its path unknown)"
    );
}
