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

impl FractadyneApp {
    /// Compact, PII-free system-info block for issue reports (version, OS, CPU, GPU, VRAM).
    fn system_info_block(&self) -> String {
        let si = &self.sysinfo;
        let cache = match (si.l2_kb, si.l3_kb) {
            (0, 0) => "—".to_string(),
            (l2, 0) => format!("L2 {l2} KB"),
            (l2, l3) => format!("L2 {l2} KB / L3 {l3} KB"),
        };
        let vram = if si.vram_mb > 0 { format!("{} MB", si.vram_mb) } else { "unknown".to_string() };
        format!(
            "Fractadyne v{}\n{}\nOS:   {} / {}\nCPU:  {} ({} physical / {} logical, {})\nGPU:  {} ({})\nVRAM: {}\nBignum: {} (built with: {})\n",
            version_string(),
            now_utc_string(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            if si.cpu.is_empty() { "unknown" } else { si.cpu.as_str() },
            si.physical,
            si.logical,
            cache,
            self.gpu_name,
            self.gpu_backend,
            vram,
            // Both halves matter in a bug report: which backend this session actually iterated in,
            // and which ones the build could have used. A deep-zoom report without them cannot be
            // reproduced once more than one backend ships.
            fractadyne_core::backend_status_line(),
            fractadyne_core::built_in_backends(),
        )
    }

    /// Email subject line for the issue report — the issue type, so it triages in the inbox.
    pub(crate) fn report_subject(&self) -> String {
        format!("Fractadyne issue: {}", self.report.kind.label())
    }

    /// Assemble the full issue-report text from the dialog state + live diagnostics — exactly what
    /// the preview shows and what Copy/Save/Email use. Nothing is transmitted here.
    pub(crate) fn build_report(&self) -> String {
        let mut s = String::new();
        s.push_str("Fractadyne issue report\n");
        s.push_str(&format!("To: {REPORT_EMAIL}\n"));
        s.push_str(&format!("Type: {}\n", self.report.kind.label()));
        if self.report.severity != Severity::Unspecified {
            s.push_str(&format!("Severity: {}\n", self.report.severity.label()));
        }
        if self.report.repro != Repro::Unspecified {
            s.push_str(&format!("Reproducibility: {}\n", self.report.repro.label()));
        }
        s.push('\n');
        s.push_str("== Description ==\n");
        let d = self.report.description.trim();
        s.push_str(if d.is_empty() { "(none provided)" } else { d });
        s.push_str("\n\n");
        if self.report.include_sysinfo {
            s.push_str("== System ==\n");
            s.push_str(&self.system_info_block());
            s.push('\n');
            // The machine profile (`machine`): OS build, CPU, every GPU with its driver, Windows' GPU
            // timeout settings, the driver resets in the event log. Names neither user nor computer.
            if let Some(m) = crate::machine::cached_text() {
                s.push_str("== Machine ==\n");
                s.push_str(&m);
                s.push('\n');
            }
        }
        if self.report.include_location {
            s.push_str("== Current location (.fdn) ==\n");
            s.push_str(&crate::export::wrap_view_text(&self.view_metadata()));
            s.push('\n');
        }
        if self.report.include_crash {
            if let Some((name, body)) = crate::diag::latest_crash() {
                s.push_str(&format!("== Latest crash report ({name}) ==\n"));
                s.push_str(body.trim_end());
                s.push_str("\n\n");
            }
        }
        // The exact location the crash happened at — the crash report's manifest omits the
        // coordinates, and after a device-loss relaunch "Current location" above is Home, so this is
        // the only artifact that lets a maintainer reproduce the loss.
        if self.report.include_crash_view {
            if let Some((name, body)) = crate::diag::latest_crash_view() {
                s.push_str(&format!("== Latest crash view ({name}) — the location that crashed ==\n"));
                s.push_str(body.trim_end());
                s.push_str("\n\n");
            }
        }
        // Before the log, so a reader meets the machine-validated verdict before the raw tail.
        if self.report.include_test {
            if let Some(block) = self.test_result_block() {
                s.push_str("== Diagnostics test result ==\n");
                s.push_str(block.trim_end());
                s.push_str("\n\n");
            }
        }
        if self.report.include_frames {
            if let Some(block) = crate::diag::frame_record::report_section() {
                s.push_str(&block);
                s.push('\n');
            }
        }
        if self.report.include_log {
            if let Some(log) = crate::diag::recent_log(48 * 1024) {
                s.push_str("== Recent log (tail) ==\n");
                s.push_str(log.trim_end());
                s.push('\n');
            }
        }
        // ⚠Issues are PUBLIC and the home directory's path is the account name. Every section is
        // redacted — the log tail names paths under it (logs dir, share, config), and so can a
        // crash report. The session id, version, commit, adapter and tunables are kept: they are
        // what makes a report attributable, and none of them names the user.
        crate::diag::redact_home(&s)
    }
}
