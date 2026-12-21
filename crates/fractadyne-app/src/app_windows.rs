//! The accelerated-download, help and update windows, the toasts and the MPFR recovery check.

use super::*;

/// Direct download URL for the accelerated package matching `version`.
///
/// Version-MATCHED on purpose. The two builds share settings, saved session and locations, so a
/// user can move between them freely -- which is exactly why handing them a "latest" link would be
/// the one way to cause confusion here: they would be running two different feature sets against
/// one shared session without being told.
///
/// `version` is `sysinfo::version_string()`, which carries a "(build N)" suffix that is not part
/// of the tag. Pinned by test against the names `scripts/build-accelerated.ps1` and
/// `scripts/build-accelerated.sh` actually produce: if either side is renamed, the link dies
/// silently, and a dead download link in a menu is worse than no menu entry.
///
/// ⚠**Platform-matched as well as version-matched.** Handing a Linux user the Windows `.zip` is
/// the same class of failure as handing them the wrong version — the link resolves, the download
/// works, and the file is useless. The two packages are built by the `windows-accelerated` and
/// `linux-accelerated` jobs in `release.yml`, which the publish step both waits on, so a
/// published release always has the asset this returns.
pub(crate) fn accelerated_asset_url(version: &str) -> String {
    let tag = format!("v{}", version.split_whitespace().next().unwrap_or(version));
    // Only these two are built. Anything else (macOS, a BSD) has no accelerated package at all,
    // and the dialog says so rather than offering a link that 404s — see `accelerated_window`.
    let suffix = if cfg!(target_os = "windows") {
        "windows-x64-accelerated.zip"
    } else {
        "linux-x64-accelerated.tar.gz"
    };
    format!("https://github.com/WindySnowOwl/fractadyne/releases/download/{tag}/fractadyne-{tag}-{suffix}")
}

/// Is there an accelerated package for the platform this build is running on? Only Windows and
/// Linux x64 are built (`release.yml`), so on anything else the "Faster deep zoom" dialog must
/// not offer a download link.
pub(crate) fn accelerated_package_exists_for_platform() -> bool {
    cfg!(any(target_os = "windows", target_os = "linux"))
}

#[cfg(test)]
#[path = "../tests/unit/app_windows/accelerated_link.rs"]
mod accelerated_link;
