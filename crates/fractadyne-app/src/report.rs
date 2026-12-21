//! Issue reporting (Help > Report an issue).

use super::*;

/// Where the issue reporter sends to (Help → Report an issue…). The project's own support mailbox
/// as of 2026-08-15, confirmed live before this was changed — a dead support address is worse than
/// none, which is why the TODO entry for it waited on the mailbox actually existing.
pub(crate) const REPORT_EMAIL: &str = "feedback@fractadyne.org";

/// GitHub issue tracker — the PRIMARY reporting channel (public, searchable, and other users can
/// confirm/subscribe); email stays as the private fallback.
pub(crate) const ISSUES_URL: &str = "https://github.com/WindySnowOwl/fractadyne/issues";

/// Minimal percent-encoding for a `mailto:` subject/body component (keeps RFC 3986 unreserved).
pub(crate) fn mailto_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// What kind of issue is being reported (drives the report header + email subject).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum IssueKind {
    Crash,
    Rendering,
    Performance,
    Ui,
    Feature,
    Other,
}

impl IssueKind {
    pub(crate) const ALL: [IssueKind; 6] = [
        IssueKind::Crash,
        IssueKind::Rendering,
        IssueKind::Performance,
        IssueKind::Ui,
        IssueKind::Feature,
        IssueKind::Other,
    ];
    /// The kind in the language in use, for the report window.
    pub(crate) fn ui_label(self) -> String {
        match self {
            IssueKind::Crash => tr!(issue_kind_crash),
            IssueKind::Rendering => tr!(issue_kind_rendering),
            IssueKind::Performance => tr!(issue_kind_performance),
            IssueKind::Ui => tr!(issue_kind_ui),
            IssueKind::Feature => tr!(issue_kind_feature),
            IssueKind::Other => tr!(issue_kind_other),
        }
    }
    /// The kind in English, as the report sent to the maintainer names it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            IssueKind::Crash => "Application crash / freeze",
            IssueKind::Rendering => "Incorrect rendering",
            IssueKind::Performance => "Performance issue",
            IssueKind::Ui => "UI / usability issue",
            IssueKind::Feature => "Feature request",
            IssueKind::Other => "Other",
        }
    }
}

/// Optional severity for triage (`Unspecified` = omitted from the report).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Severity {
    Unspecified,
    Low,
    Medium,
    High,
    Blocking,
}

impl Severity {
    pub(crate) const ALL: [Severity; 5] = [
        Severity::Unspecified,
        Severity::Low,
        Severity::Medium,
        Severity::High,
        Severity::Blocking,
    ];
    /// The severity in the language in use, for the report window.
    pub(crate) fn ui_label(self) -> String {
        match self {
            Severity::Unspecified => "—".to_string(),
            Severity::Low => tr!(severity_low),
            Severity::Medium => tr!(severity_medium),
            Severity::High => tr!(severity_high),
            Severity::Blocking => tr!(severity_blocking),
        }
    }
    /// The severity in English, as the report names it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Severity::Unspecified => "—",
            Severity::Low => "Low",
            Severity::Medium => "Medium",
            Severity::High => "High",
            Severity::Blocking => "Blocking",
        }
    }
}

/// How reproducible the issue is (`Unspecified` = omitted from the report).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Repro {
    Unspecified,
    Always,
    Sometimes,
    Once,
    Cannot,
}

impl Repro {
    pub(crate) const ALL: [Repro; 5] =
        [Repro::Unspecified, Repro::Always, Repro::Sometimes, Repro::Once, Repro::Cannot];
    /// How reproducible, in the language in use, for the report window.
    pub(crate) fn ui_label(self) -> String {
        match self {
            Repro::Unspecified => "—".to_string(),
            Repro::Always => tr!(repro_always),
            Repro::Sometimes => tr!(repro_sometimes),
            Repro::Once => tr!(repro_once),
            Repro::Cannot => tr!(repro_cannot),
        }
    }
    /// The same in English, as the report names it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Repro::Unspecified => "—",
            Repro::Always => "Always",
            Repro::Sometimes => "Sometimes",
            Repro::Once => "Happened once",
            Repro::Cannot => "Can't reproduce",
        }
    }
}

/// The GitHub new-issue URL for a report with `subject`. The report body itself rides the
/// clipboard, not the URL (length limits), so the body here is only a paste hint.
pub(crate) fn issue_new_url(subject: &str) -> String {
    format!(
        "{ISSUES_URL}/new?title={}&body={}",
        mailto_encode(subject),
        mailto_encode(
            "<!-- The full report is on your clipboard — paste it here (Ctrl+V). \
             Screenshots can be dragged in. -->\n\n"
        ),
    )
}

/// The `mailto:` fallback for reporters without a GitHub account, addressed to [`REPORT_EMAIL`].
pub(crate) fn issue_mailto_url(subject: &str) -> String {
    format!(
        "mailto:{REPORT_EMAIL}?subject={}&body={}",
        mailto_encode(subject),
        mailto_encode(
            "The full report has been copied to your clipboard — paste it here (Ctrl+V). \
             You can also attach a saved report file.\n\n"
        ),
    )
}

/// State for the "Report an issue" dialog: the classification, description, which artifacts to
/// include, and the last status line. The report is assembled on demand from these + live
/// diagnostics ([`FractadyneApp::build_report`]); nothing is sent until the user acts.
pub(crate) struct ReportState {
    pub(crate) open: bool,
    pub(crate) kind: IssueKind,
    pub(crate) severity: Severity,
    pub(crate) repro: Repro,
    pub(crate) description: String,
    pub(crate) include_sysinfo: bool,
    pub(crate) include_location: bool,
    pub(crate) include_log: bool,
    /// Include the frame record: the session header, the last minute of per-second summaries,
    /// and the last 40 frames. The log tail's 48 KB was about 12 s of a failing session.
    pub(crate) include_frames: bool,
    pub(crate) include_crash: bool,
    /// Include the newest `crash-view-*.fdn` — the exact location a crash happened at. Its own
    /// artifact because the crash report omits the coordinates and a device-loss relaunch reopens at
    /// Home, so neither "Current location" nor "Latest crash report" carries the reproducing view.
    pub(crate) include_crash_view: bool,
    /// Include the most recent Diagnostics test result. Off unless a test has actually been run
    /// and the user chose to attach it — an issue that claims a test result it doesn't have is
    /// worse than one that claims nothing.
    pub(crate) include_test: bool,
    pub(crate) msg: Option<String>,
}

impl Default for ReportState {
    fn default() -> Self {
        // Include everything by default (crash auto-drops when there's none); system info is opt-out.
        Self {
            open: false,
            kind: IssueKind::Other,
            severity: Severity::Unspecified,
            repro: Repro::Unspecified,
            description: String::new(),
            include_sysinfo: true,
            include_location: true,
            include_log: true,
            include_frames: true,
            include_crash: true,
            include_crash_view: true,
            include_test: false,
            msg: None,
        }
    }
}
