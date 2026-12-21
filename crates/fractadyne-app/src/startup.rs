//! Process start-up helpers: logging the product fusion, exit, argument parsing and `@file` expansion, and the task-mode flags.

use super::*;

/// The start log's line for a device's product-fusion verdict (`fractadyne_gpu::detect_product_fusion`).
pub(crate) fn log_product_fusion(which: &str, fusion: &Result<fractadyne_gpu::FusionVerdict, fractadyne_gpu::GpuError>) {
    let line = match fusion {
        Ok(v) if v.barrier() => format!(
            "{which}: product barrier ON — this compiler fuses two_prod's product ({} of {} probe results differ from the code as written)",
            v.differ, v.of
        ),
        Ok(v) => format!("{which}: product barrier off — no fusion found ({} probe results as written)", v.of),
        Err(e) => format!("{which}: the product-fusion probe did not run ({e}) — no barrier"),
    };
    diag::log_line("gpu", &line);
}

/// Say so when a device's iterate pipelines are built in two halves, split by precision mode
/// (`fractadyne_gpu::iter_split`: on OpenGL, whose compiler on an old Intel card crashed linking
/// them whole).
pub(crate) fn log_iter_split(which: &str, device: &eframe::wgpu::Device) {
    if fractadyne_gpu::iter_split::split_for(device) {
        diag::log_line("gpu", &format!("{which}: iterate pipelines split by precision mode (modes 0 and 1 in one, mode 2 in the other)"));
    }
}

/// Terminate the process, disarming the unclean-exit marker first. EVERY `std::process::exit` in
/// this crate goes through here: `exit` runs no destructors and no hooks, so a marker left armed
/// by a deliberate quit would be reported as a crash on the next launch. One choke point is the
/// only way to be sure none was missed.
pub(crate) fn exit(code: i32) -> ! {
    // A task logs its exit code and holds its own log to `validation/logcheck-rules.toml`; a rule
    // it broke turns a 0 into a 1 (`harness::logcheck::at_exit`).
    // A harness can do all its work inside one frame, so the per-frame check never saw it.
    let _ = driver_cache::log_once();
    let code = harness::logcheck::at_exit(code);
    diag::end_session();
    std::process::exit(code)
}

/// The mirrors and lenses of the command line (design/optics.md): `--element KIND,...` up to four,
/// `--element-softness S`. A value `Element::held` or `Optics::new` would repair is refused instead:
/// a typed setting is never changed without a word.
pub(crate) fn cli_optics(args: &[String]) -> fractadyne_core::optics::Optics {
    use fractadyne_core::optics::{
        Optics, Shape, BOUNCE_MAX, BOUNCE_MIN, BULGE_MAX, BULGE_MIN, ELEMENTS_MAX, LENGTH_MIN,
        SOFTNESS_DEFAULT, SOFTNESS_MAX,
    };
    let given: Vec<&String> = args
        .windows(2)
        .filter(|w| w[0] == "--element")
        .map(|w| &w[1])
        .collect();
    if given.len() > ELEMENTS_MAX {
        eprintln!(
            "fractadyne: --element: at most {ELEMENTS_MAX} mirrors and lenses, not {}.",
            given.len()
        );
        crate::exit(2)
    }
    let mut list = Vec::new();
    for a in &given {
        // The view files' and tours' form too (`masses_text::parse_element`).
        let e = match masses_text::parse_element(a) {
            Ok(e) => e,
            Err(why) => {
                eprintln!("fractadyne: --element '{a}': {why}, separated by commas.");
                crate::exit(2)
            }
        };
        let (ax, ay, bx, by, extra) = match e.shape {
            Shape::Line { ax, ay, bx, by } => (ax, ay, bx, by, 0.0),
            Shape::Lens {
                ax,
                ay,
                bx,
                by,
                focal,
            } => (ax, ay, bx, by, focal),
            Shape::Arc {
                ax,
                ay,
                bx,
                by,
                bulge,
            } => (ax, ay, bx, by, bulge),
            Shape::Parabola {
                vx,
                vy,
                fx,
                fy,
                half,
            } => (vx, vy, fx, fy, half),
        };
        if let Some(x) = [ax, ay, bx, by, extra, e.strength, e.bounce]
            .iter()
            .find(|x| !x.is_finite())
        {
            eprintln!("fractadyne: --element '{a}': {x} is not a finite number.");
            crate::exit(2)
        }
        if (bx - ax).hypot(by - ay) <= LENGTH_MIN {
            eprintln!(
                "fractadyne: --element '{a}': its two points must be more than {LENGTH_MIN} apart."
            );
            crate::exit(2)
        }
        let rule = match e.shape {
            Shape::Lens { focal, .. } if focal.abs() < LENGTH_MIN => Some(format!(
                "FOCAL must be at least {LENGTH_MIN} in size (negative spreads)"
            )),
            Shape::Arc { bulge, .. } if !(BULGE_MIN..=BULGE_MAX).contains(&bulge.abs()) => {
                Some(format!("BULGE must be {BULGE_MIN} to {BULGE_MAX} in size (1 is a half circle; negative bulges the other way)"))
            }
            Shape::Parabola { half, .. } if half < LENGTH_MIN => {
                Some(format!("HALF must be {LENGTH_MIN} or more"))
            }
            _ if !(BOUNCE_MIN..=BOUNCE_MAX).contains(&e.bounce) => Some(format!(
                "BOUNCE must be {BOUNCE_MIN} to {BOUNCE_MAX} (0 the mirror's own bounce)"
            )),
            _ => None,
        };
        if let Some(rule) = rule {
            eprintln!("fractadyne: --element '{a}': {rule}.");
            crate::exit(2)
        }
        list.push(e);
    }
    let softness = match args
        .windows(2)
        .find(|w| w[0] == "--element-softness")
        .map(|w| w[1].as_str())
    {
        None => SOFTNESS_DEFAULT,
        Some(v) => match v.trim().parse::<f64>() {
            Ok(s) if (0.0..=SOFTNESS_MAX).contains(&s) => s,
            _ => {
                eprintln!("fractadyne: --element-softness '{v}': a number from 0 (hard edges) to {SOFTNESS_MAX}.");
                crate::exit(2)
            }
        },
    };
    Optics::new(list, softness)
}

/// Parse the value of an option that WAS SUPPLIED, or exit saying so.
///
/// Replaces the `val("--x").and_then(|s| s.parse::<T>().ok())` idiom, which conflates two things
/// that are not alike: the option is ABSENT (fall back to the default — correct, and still what
/// happens, because the caller only reaches here inside `Some`), and the option is PRESENT with a
/// value we cannot read (fall back to the default — a bug, because the program then does real,
/// expensive, wrong work and exits 0). `--zoom` shipped in the second state long enough for the
/// benchmark kit to measure a whole-set frame against a deep one and report a ratio; the only
/// reason it was ever noticed is that somebody looked at the picture. Every option that steers a
/// render or a comparison goes through here now, so an unreadable value is a message, not a
/// plausible-looking result.
pub(crate) fn arg_parse<T: std::str::FromStr>(name: &str, s: &str, expect: &str) -> T {
    match s.parse::<T>() {
        Ok(v) => v,
        Err(_) => {
            eprintln!("fractadyne: {name}: cannot read \"{s}\" as {expect}.");
            crate::exit(2)
        }
    }
}

/// `--flag TOKEN` for a type parsed from a fixed vocabulary, fatal when supplied and
/// unreadable. Same reason as [`arg_parse`]: a benchmark handed an unrecognized preset
/// silently ran a DIFFERENT workload and still printed a complete, plausible report, with
/// the preset it actually used named in the output where nobody rereads it.
pub(crate) fn arg_token<T>(name: &str, s: &str, parse: impl Fn(&str) -> Option<T>, expect: &str) -> T {
    match parse(s) {
        Some(v) => v,
        None => {
            eprintln!("fractadyne: {name}: cannot read \"{s}\" as {expect}.");
            crate::exit(2)
        }
    }
}

/// `--size` as `WIDTH` or `WIDTHxHEIGHT`, fatal when supplied and unreadable. A silent fallback
/// here renders at the WRONG RESOLUTION and says nothing — the exact shape of the benchmark-kit
/// defect where one renderer was handed 1280x720 while every other lane ran 1920x1080.
pub(crate) fn arg_size(name: &str, s: &str) -> (Option<u32>, Option<u32>) {
    let parsed = parse_size(s);
    // A bare width is legitimate, but ONLY when there was no separator for a height to have
    // failed on. `parse_size` parses the halves independently and returns (Some(w), None) for
    // BOTH "1920" and "1920x108O", so accepting the second drops a height that WAS supplied,
    // without a word: the tour then renders at the script's height, and the single-image lane
    // at whatever aspect the restored session happens to have, which is not even reproducible.
    // That is this entire class again, inside the fix for it.
    let readable = match parsed {
        (Some(_), Some(_)) => true,
        (Some(_), None) => !size_has_separator(s),
        _ => false,
    };
    if !readable {
        eprintln!("fractadyne: {name}: cannot read \"{s}\" as WIDTH or WIDTHxHEIGHT.");
        crate::exit(2)
    }
    parsed
}

/// A full-precision coordinate pair for a view at magnification `2^log2mag`, fatal when either
/// half is unreadable. `parse_bf` returns `None` on anything it cannot read and the `?` collapsed
/// the PAIR, so one stray character in a pasted y ordinate threw the whole location away and
/// rendered the fractal default center at the requested depth — solid interior, full cost, exit 0.
///
/// ⛔Parsed at the VIEW's precision, `precision_for_octaves(log2mag)` — what the Viewport carries
/// and the Go-to box parses at. It was `parse_real_expr(text, 0)`, so a decimal kept only the
/// parser's natural precision for its digits (~64 bits for a short one) at ANY depth: the π points
/// (scripts/pi_points.py, 2026-11-03) found `0.25000000000001` at 2^71.8 about 40 pixels from
/// itself — the cusp at 1e-14 counted 31,415,920, the same text padded to 55 digits 31,415,925,
/// and π's law says 31,415,926.5 less about 2. `--truth` shares this parser, so it agreed with the
/// shifted render, and only the law could see it. Callers therefore read the zoom FIRST.
pub(crate) fn arg_center(name: &str, xs: &str, ys: &str, log2mag: f64) -> (fractadyne_core::BigFloat, fractadyne_core::BigFloat) {
    let octaves = if log2mag.is_finite() { log2mag.max(0.0).ceil() as u64 } else { 0 };
    let prec = fractadyne_core::precision_for_octaves(octaves);
    let one = |t: &str| match fractadyne_core::parse_real_expr(t, prec) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("fractadyne: {name}: cannot read \"{t}\" as a coordinate: {e}.");
            crate::exit(2)
        }
    };
    (one(xs), one(ys))
}

#[cfg(test)]
#[path = "../tests/unit/startup/arg_center_tests.rs"]
mod arg_center_tests;

/// Tokenize an args (response) file: whitespace-separated tokens, honoring `"…"` / `'…'` quoting so
/// values with spaces survive, with `#` starting a comment to end of line (outside quotes). One
/// token per argument — the same as typing them on the command line.
fn tokenize_args_file(text: &str) -> Vec<String> {
    let mut toks = Vec::new();
    for line in text.lines() {
        let mut cur = String::new();
        let mut in_tok = false;
        let mut quote: Option<char> = None;
        for c in line.chars() {
            match quote {
                Some(q) => {
                    if c == q {
                        quote = None;
                    } else {
                        cur.push(c);
                    }
                }
                None if c == '"' || c == '\'' => {
                    quote = Some(c);
                    in_tok = true;
                }
                None if c == '#' => break, // comment to end of line
                None if c.is_whitespace() => {
                    if in_tok {
                        toks.push(std::mem::take(&mut cur));
                        in_tok = false;
                    }
                }
                None => {
                    cur.push(c);
                    in_tok = true;
                }
            }
        }
        if in_tok {
            toks.push(cur);
        }
    }
    toks
}

/// Expand `@FILE` response-file arguments and `--args-file FILE` in `raw`, recursively (bounded), so
/// an entire command line can be kept in a text file. Each referenced file's tokens are spliced in
/// place; every other argument passes through untouched. `#` comments and quoting are supported.
/// A missing/unreadable file is a hard error (the `@`/`--args-file` sigil is an explicit request).
pub(crate) fn expand_arg_files(raw: &[String]) -> Result<Vec<String>, String> {
    // F-02: depth alone does not bound expansion — a single huge file, an over-long token, or
    // exponential fan-out through repeated includes can each exhaust memory/startup time before
    // diagnostics exist. Bound every axis: per-file bytes, cumulative bytes, expanded-token count,
    // one token's length, nesting depth, AND include cycles (by canonicalized identity).
    const MAX_DEPTH: u32 = 16;
    const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024; // one response file (matches the .kfr/Imagina cap)
    const MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024; // all response files read, combined
    const MAX_TOKENS: usize = 100_000; // final argv length after expansion
    const MAX_TOKEN_LEN: usize = 64 * 1024; // one argument (a path/url/number fits with room to spare)

    struct Ctx {
        out: Vec<String>,
        total_bytes: u64,
        // Canonicalized include stack: detects A→B→A rings while still allowing the same file to be
        // included twice in sequence (bounded, legitimate). The byte/token caps bound fan-out.
        active: Vec<std::path::PathBuf>,
    }

    fn push_tok(ctx: &mut Ctx, tok: String) -> Result<(), String> {
        if tok.len() > MAX_TOKEN_LEN {
            return Err(format!(
                "args file token too long ({} bytes; max {MAX_TOKEN_LEN})",
                tok.len()
            ));
        }
        if ctx.out.len() >= MAX_TOKENS {
            return Err(format!("args file expansion produced too many arguments (max {MAX_TOKENS})"));
        }
        ctx.out.push(tok);
        Ok(())
    }

    fn go(ctx: &mut Ctx, args: &[String], depth: u32) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("--args-file nesting too deep (cycle?)".to_string());
        }
        let mut i = 0;
        while i < args.len() {
            let a = &args[i];
            let path = if let Some(p) = a.strip_prefix('@') {
                Some(p.to_string())
            } else if a == "--args-file" || a == "--args" {
                i += 1;
                Some(args.get(i).ok_or("--args-file needs a file path")?.clone())
            } else {
                None
            };
            match path {
                Some(p) => {
                    // Cycle detection by canonicalized identity; fall back to the raw path if it
                    // can't be canonicalized (the read below then reports the real error).
                    let canon = std::fs::canonicalize(&p)
                        .unwrap_or_else(|_| std::path::PathBuf::from(&p));
                    if ctx.active.contains(&canon) {
                        return Err(format!("args file '{p}': include cycle"));
                    }
                    // Per-file and cumulative byte caps, checked from metadata BEFORE reading in.
                    let len = std::fs::metadata(&p)
                        .map_err(|e| format!("args file '{p}': {e}"))?
                        .len();
                    if len > MAX_FILE_BYTES {
                        return Err(format!(
                            "args file '{p}': too large ({len} bytes; max {MAX_FILE_BYTES})"
                        ));
                    }
                    ctx.total_bytes = ctx.total_bytes.saturating_add(len);
                    if ctx.total_bytes > MAX_TOTAL_BYTES {
                        return Err(format!(
                            "args files exceed the combined size limit ({MAX_TOTAL_BYTES} bytes)"
                        ));
                    }
                    let text = std::fs::read_to_string(&p)
                        .map_err(|e| format!("args file '{p}': {e}"))?;
                    let toks = tokenize_args_file(&text);
                    ctx.active.push(canon);
                    go(ctx, &toks, depth + 1)?;
                    ctx.active.pop();
                }
                None => push_tok(ctx, a.clone())?,
            }
            i += 1;
        }
        Ok(())
    }

    let mut ctx = Ctx { out: Vec::new(), total_bytes: 0, active: Vec::new() };
    go(&mut ctx, raw, 0)?;
    Ok(ctx.out)
}

#[cfg(test)]
#[path = "../tests/unit/startup/arg_files.rs"]
mod arg_files;

/// The command line after `@file` / `--args-file` expansion, set once at the top of `main`.
pub(crate) static EFFECTIVE_ARGS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// This process's arguments AFTER args-file expansion (`argv[0]` first). Anything that asks what
/// the process was launched to do reads this, never `std::env::args()`: the raw list of
/// `fractadyne @args.txt` is the file name alone, so a `--render` launched that way was not a task
/// — no log check ran at exit, the harness-only gates stayed on, and a lost device would have
/// relaunched it. Falls back to the raw arguments where `main` did not run (unit tests).
pub(crate) fn effective_args() -> &'static [String] {
    EFFECTIVE_ARGS.get_or_init(|| std::env::args().collect())
}

/// Whether this process was launched to run a HARNESS or an offline job rather than to be sat in
/// front of. Used only to decide that a lost device must NOT relaunch.
///
/// A harness that resurrects itself is worse than one that dies. `--selftest` and `--livetest` drive
/// the real windowed app (which is why the welcome dialog once blocked them), so before this the
/// device-lost handler would spawn a FRESH PROCESS RE-RUNNING THE SAME TASK FLAGS: a `--torture` rung
/// would orphan a GUI window its supervisor knows nothing about, and a `--livetest` could end up with
/// two concurrent gates writing the same log. The guard was previously `elapsed_s() > 60`, which hid
/// this for short runs by accident; it needs to be explicit.
///
/// Deliberately BROADER than `launched_for_a_task` (which exists for the welcome dialog): listing an
/// extra flag here only ever means "do not relaunch", which is the safe direction. ⚠Add new harness
/// and offline-job flags here.
pub(crate) fn is_task_invocation<S: AsRef<str>>(args: &[S]) -> bool {
    args.iter().any(|a| TASK_FLAGS.contains(&a.as_ref()))
}

/// Every harness and offline-job flag (see [`is_task_invocation`]). ⚠Add new ones here.
const TASK_FLAGS: &[&str] = &[
    "--selftest", "--livetest", "--divetest", "--uitest", "--juliadive", "--dualsettle",
    "--play-tour",
    "--bench-matrix", "--coloring-matrix", "--benchmark", "--profile", "--reusetest", "--resizetest", "--frametest",
    "--render", "--render-iter", "--render-lanes", "--render-tour", "--render-expmap", "--assemble", "--render-zoom-video", "--torture", "--gputest", "--oomtest", "--refdiag",
    "--find-minibrot", "--check-updates", "--crosscheck-f3", "--autodive", "--motiontest",
    "--zoomtest",
    "--chunk-sweep", "--deviceloss-repro", "--bench-bignum", "--truth", "--shot", "--soak", "--pickcheck",
    "--recordtest", "--farm-render", "--render-client", "--farmtest", "--list-adapters", "--discover",
];

/// The task a command line runs, by name (`soak` for `--soak …`): the first task flag in it. The
/// one definition `--logcheck` keys its per-harness bounds on, whether it reads this process's own
/// arguments at exit or a log's `args:` line.
pub(crate) fn task_mode_of<S: AsRef<str>>(args: &[S]) -> Option<&'static str> {
    args.iter()
        .find_map(|a| TASK_FLAGS.iter().find(|f| **f == a.as_ref()))
        .map(|f| &f[2..])
}

/// Every name [`task_mode_of`] can return.
pub(crate) fn task_mode_names() -> impl Iterator<Item = &'static str> {
    TASK_FLAGS.iter().map(|f| &f[2..])
}

/// [`task_mode_of`] over this process's own arguments, read once.
pub(crate) fn task_mode() -> Option<&'static str> {
    static MODE: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| task_mode_of(effective_args().get(1..).unwrap_or_default()))
}

/// Whether THIS process was launched for a task (`is_task_invocation` over its own arguments),
/// read once. The runtime gate behind "off under harnesses" for features that must not perturb a
/// recorded baseline — the interactive reference lookahead, progressive supersampling.
pub(crate) fn launched_as_task() -> bool {
    static TASK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TASK.get_or_init(|| is_task_invocation(effective_args().get(1..).unwrap_or_default()))
}

/// The `FRACTADYNE_PALETTE_AA` override of the palette anti-aliasing, a developer's A/B switch over
/// the view's own setting ([`FractadyneApp::palette_aa`]): `distance` (or `de`) for the footprint
/// from the distance estimate (coloring plan C8), `neighbors` (or `1`/`on`, its old meaning) for the
/// one from the next pixels' coordinates, `off` for none. Unset or anything else: the setting.
pub(crate) fn palette_aa_override() -> Option<fractadyne_gpu::PaletteAa> {
    match std::env::var("FRACTADYNE_PALETTE_AA").ok().as_deref().map(str::trim) {
        Some("distance") | Some("de") => Some(fractadyne_gpu::PaletteAa::Distance),
        Some("1") | Some("on") | Some("true") | Some("yes") | Some("neighbors") => Some(fractadyne_gpu::PaletteAa::Neighbors),
        Some("0") | Some("off") | Some("false") | Some("no") => Some(fractadyne_gpu::PaletteAa::Off),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../tests/unit/startup/task_invocation.rs"]
mod task_invocation;
