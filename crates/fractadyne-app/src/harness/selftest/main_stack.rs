//! The self-test `main-stack`: the main thread's stack reserve, read back from this exe's own
//! header. Set at 16 MB by the build script (`build.rs`, `main_thread_stack`); the linker's default
//! is 1 MB, which a graphics driver compiling a shader under the self-test's 518 KB frame
//! overflowed (the RX 6800 XT, `round-trip`, 2026-11-28).

use super::SelfCheck;

/// The least reserve the check accepts.
const MAIN_STACK_MIN: u64 = 16 << 20;

/// A PE32+ image's `SizeOfStackReserve`, from its first 4 KB.
fn stack_reserve(head: &[u8]) -> Option<u64> {
    let at = |o: usize, n: usize| head.get(o..o + n);
    let pe = u32::from_le_bytes(at(0x3c, 4)?.try_into().ok()?) as usize;
    if at(pe, 4)? != b"PE\0\0" {
        return None;
    }
    let opt = pe + 24;
    // PE32+ (0x20b): the reserve is the u64 at 72 in the optional header.
    if u16::from_le_bytes(at(opt, 2)?.try_into().ok()?) != 0x20b {
        return None;
    }
    Some(u64::from_le_bytes(at(opt + 72, 8)?.try_into().ok()?))
}

#[cfg(test)]
#[path = "../../../tests/unit/harness/selftest/main_stack/main_stack_tests.rs"]
mod main_stack_tests;

/// The group's one check (see the module).
#[inline(never)]
pub(super) fn main_stack_checks() -> Vec<SelfCheck> {
    if !cfg!(windows) {
        return vec![SelfCheck {
            category: "consistency",
            name: "the main thread's stack reserve".into(),
            params: "not Windows: the system gives the main thread its stack (8 MB on Linux and macOS)".into(),
            result: "not applicable".into(),
            threshold: "none",
            pass: true,
        }];
    }
    let read = std::env::current_exe().ok().and_then(|p| {
        use std::io::Read;
        let mut head = vec![0u8; 4096];
        let n = std::fs::File::open(&p).ok()?.read(&mut head).ok()?;
        head.truncate(n);
        Some((p, stack_reserve(&head)))
    });
    let reserve = read.as_ref().and_then(|r| r.1);
    vec![SelfCheck {
        category: "consistency",
        name: "the main thread's stack reserve holds a driver's shader compile under the self-test".into(),
        params: format!("this exe's header ({:?})", read.as_ref().map(|r| r.0.display().to_string())),
        result: format!("{reserve:?} bytes reserved"),
        threshold: "at least 16 MB (the linker's default 1 MB overflowed on the RX 6800 XT, 2026-11-28)",
        pass: reserve.is_some_and(|r| r >= MAIN_STACK_MIN),
    }]
}
