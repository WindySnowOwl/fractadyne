//! Scripting & benchmark: TOML keyframe camera tours (`Tools -> Play tour`) and the
//! built-in benchmark tour, plus the playback engine that glides center+zoom along the
//! timeline and samples FPS/CPU/RAM. `Playback`/`Bench` are pub(crate) (held as app state).

use crate::orbit_marks::OrbitLook;
use crate::{now_utc_string, process_memory, version_string, FractadyneApp, FractalKind};
use serde::Deserialize;


/// Script schema version. **v2 is a breaking restructure of v1** — absolute keyframe times, one
/// `[[annotation]]` array, `[render]`, `[[location]]`, `zoom` strings, per-keyframe budgets — and
/// there is deliberately no v1 reader: a v1 script is rejected with a migration message rather
/// than silently mis-played (its `secs`/`mag` keys simply don't exist in v2, so every keyframe
/// would land at t=0, zoom 1). Purely additive new keys don't need a bump (unknown keys are
/// ignored, missing ones default). A script whose `format_version` exceeds this is from a newer
/// build: we still play the parts we understand but warn that newer features may not apply.
///
/// 3 — `[render.coloring] light_angle` in degrees, counterclockwise from the right (user,
/// 2026-11-28; radians in v2, which still plays: `resolve_coloring` converts its value).
///
/// 4 — `formula_params` glide from keyframe to keyframe, as `julia_re`/`julia_im` do (user,
/// 2026-11-30). An older tour steps them at the keyframe, as it always did (`Playback::values_glide`).
///
/// 5 — `formula_slice`, a custom formula's slice. Bumped although the key is additive, and refused in
/// an older format, because an older build plays the formula untilted: this way it warns first.
///
/// 6 — a keyframe's `coloring` table, the coloring from there on (coloring plan §11, the demo tour).
/// Bumped and refused in an older format for the same reason: an older build plays the whole tour in
/// one coloring.
///
/// 7 — a keyframe's `masses` and `masses_falloff` (design/masses.md §15): the masses that pull, push
/// or swirl the orbits, gliding to the next keyframe's where it has as many under the same falloff.
/// Bumped and refused in an older format for the same reason: an older build plays the plain set.
///
/// 8 — a keyframe's `masses_momentum` (design/masses.md §17), gliding as the masses do. Bumped and
/// refused in an older format: an older build plays the masses without it.
///
/// 9 — the masses' motion (design/masses.md §18): a mass's sixth to eighth numbers (its start
/// velocity and pin), `masses_time` (how far along the motion is, gliding) and `masses_preset`. Bumped
/// and refused in an older format: an older build plays the masses standing where they start. Also
/// `mass_markers`, a marker at each mass, and `mass_grid`, the distortion grid (§19 items 4 and 5),
/// added before any release read format 9.
///
/// 10 — how a keyframe's orbit is drawn (design/masses.md §20): `orbit_steps`, `orbit_count` and
/// `orbit_to`, `orbit_style` and `orbit_unbent`. Bumped and refused in an older format: an older
/// build draws the one orbit, and without the masses.
///
/// 11 — a keyframe's `elements` and `elements_softness` (design/optics.md step 5): the mirrors and
/// lenses, each in the command line's form, gliding to the next keyframe's where it has as many of the
/// same kinds and sides. Bumped and refused in an older format: an older build plays the picture
/// without them.
///
/// 12 — the dual view's Julia pane framed by a keyframe (`julia_view_re`, `julia_view_im`,
/// `julia_view_zoom`, `julia_view_rotate`), and the masses' trails (`mass_trails`, `mass_trail_colors`,
/// `mass_trail_fade`, `mass_trail_width`, `mass_trail_comet`; design/masses.md §21). Bumped and refused in
/// an older format: an older build frames the Julia pane its own way and draws no trails.
pub(crate) const SCRIPT_FORMAT_VERSION: u32 = 12;
/// The first format whose keyframes may place mirrors and lenses.
pub(crate) const OPTICS_FORMAT: u32 = 11;
/// The first format whose keyframes may frame the Julia pane and draw the masses' trails.
pub(crate) const FRAMING_FORMAT: u32 = 12;
/// The first format whose keyframes may place masses.
pub(crate) const MASSES_FORMAT: u32 = 7;
/// The first format whose keyframes may give the masses momentum.
pub(crate) const MOMENTUM_FORMAT: u32 = 8;
/// The first format whose keyframes may set the masses moving.
pub(crate) const MOTION_FORMAT: u32 = 9;
/// The first format whose keyframes may say how the orbit is drawn.
pub(crate) const ORBIT_LOOK_FORMAT: u32 = 10;
/// The first format that may slice a formula.
pub(crate) const SLICE_FORMAT: u32 = 5;
/// The first format whose keyframes may change the coloring.
pub(crate) const KEYFRAME_COLORING_FORMAT: u32 = 6;
/// The first format whose `formula_params` glide.
const VALUES_GLIDE_FORMAT: u32 = 4;
/// The oldest format this build plays: v2 (v1 is refused with a migration message).
pub(crate) const SCRIPT_FORMAT_MIN: u32 = 2;

/// On-disk script format v2 (TOML). Keyframe `t` is the ABSOLUTE second the camera arrives (so
/// inserting a keyframe can't desync downstream narration), every element takes a stable `id`,
/// annotations share one array tagged by `kind`, and output settings live in `[render]`.
#[derive(Deserialize, Default)]
struct ScriptFile {
    #[serde(default)]
    name: String,
    /// Schema version the script was authored for. Gated by `check_format_version` *before*
    /// deserializing (a v1 file must not reach serde at all), so it's declared here only to
    /// document the key and keep the struct a faithful picture of the format.
    #[serde(default)]
    #[allow(dead_code)]
    format_version: Option<u32>,
    #[serde(default, rename = "loop")]
    loop_: bool,
    /// Output settings, so `--render-tour x.toml` with no flags reproduces the intended render
    /// and CLI flags merely override.
    #[serde(default)]
    render: RenderFile,
    /// Live-playback behavior (pacing).
    #[serde(default)]
    playback: PlaybackFile,
    /// Named coordinates, referenced by `location = "id"` from keyframes and annotations.
    #[serde(default)]
    location: Vec<LocationFile>,
    /// Named palettes, referenced by `palette = "id"` from keyframes.
    #[serde(default)]
    palette: Vec<PaletteFile>,
    /// Chapters, so one can be rendered or scrubbed in isolation (`--segment`).
    #[serde(default)]
    segment: Vec<SegmentFile>,
    #[serde(default)]
    keyframe: Vec<KeyframeFile>,
    #[serde(default)]
    annotation: Vec<AnnotationFile>,
    /// Reserved for editor-only state (selection, timeline zoom …) so an editor needs no sidecar
    /// file. Parsed and ignored by the player.
    #[serde(default)]
    #[allow(dead_code)]
    editor: Option<toml::Value>,
}

/// A number that may be written as a TOML number or a string — `zoom = 8` and `zoom = "6.5e94"`
/// both work, and only the string form survives past f64's ~1e308 ceiling.
#[derive(Deserialize, Clone)]
#[serde(untagged)]
enum NumOrStr {
    Num(f64),
    Str(String),
}

impl NumOrStr {
    fn as_string(&self) -> String {
        match self {
            NumOrStr::Num(n) => format!("{n}"),
            NumOrStr::Str(s) => s.clone(),
        }
    }
}

/// `mp4 = true` (default path next to the frames) or `mp4 = "movie.mp4"`.
#[derive(Deserialize, Clone)]
#[serde(untagged)]
enum Mp4Spec {
    Flag(bool),
    Path(String),
}

/// The `[playback]` table: how the tour behaves in the LIVE view (`Tools -> Play tour`).
/// Nothing here affects an offline render, which always renders every frame to completion.
#[derive(Deserialize, Default, Clone)]
struct PlaybackFile {
    #[serde(default)]
    pace: Option<String>,
    /// Seconds a `settled` hold may wait for the view to resolve before giving up and moving on.
    #[serde(default)]
    settle_timeout: Option<f64>,
}

/// How the live playback clock treats a renderer that can't keep up.
#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) enum Pace {
    /// Never dilate: the tour runs on the wall clock and shows whatever is ready. What a
    /// benchmark wants — the measurement IS how much the machine got done in real time.
    Realtime,
    /// Dilate the clock while the reference pipeline lags, so a dive slows instead of blurring
    /// into a stale reprojection. The default.
    #[default]
    Adaptive,
    /// Adaptive, plus: at a keyframe HOLD, stop the clock until the view has actually resolved
    /// (or `settle_timeout` elapses). The hold is where the viewer is looking at a still frame,
    /// and at depth the adaptive iteration budget needs several settled frames to climb to what
    /// the field needs — more than a 3-second hold of wall clock. Correctness over duration:
    /// what a demo reel or a regression pass wants.
    Settled,
}

impl Pace {
    fn parse(s: Option<&str>) -> Result<Pace, String> {
        match s.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            None | Some("adaptive") => Ok(Pace::Adaptive),
            Some("realtime" | "real-time") => Ok(Pace::Realtime),
            Some("settled" | "quality") => Ok(Pace::Settled),
            Some(other) => Err(format!(
                "[playback] pace = \"{other}\": expected realtime, adaptive, or settled"
            )),
        }
    }
}

/// The `[render]` table: how this tour is meant to be rendered.
#[derive(Deserialize, Default, Clone)]
struct RenderFile {
    /// `"1920x1080"` or a bare width (`"1920"`).
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    fps: Option<f64>,
    #[serde(default)]
    ss: Option<u32>,
    #[serde(default)]
    prefix: Option<String>,
    #[serde(default)]
    out: Option<String>,
    #[serde(default)]
    mp4: Option<Mp4Spec>,
    /// Iteration budget when a keyframe doesn't state its own. Without this a deep tour is at the
    /// mercy of whatever the viewer happens to have set, and auto-iter's depth formula
    /// (~220/octave) under-budgets hard fields badly: the Misiurewicz three-spar gets ~46k at
    /// 1e61× and ~71k at 1e95× where it measurably needs 222k and millions — every deep frame
    /// renders FLAT.
    #[serde(default)]
    max_iter: Option<u32>,
    /// Whether `max_iter` is a BASE that still scales with depth (`true`) or an exact count
    /// (`false`). Per-keyframe `max_iter` is always exact.
    #[serde(default)]
    auto_iter: Option<bool>,
    /// Burn a small zoom/coordinate HUD into the top-left of every frame (also `--show-location`).
    #[serde(default)]
    show_location: Option<bool>,
    /// Auto-normalize the palette cycle to each frame's escape-value range, temporally smoothed
    /// across frames so a video doesn't shimmer (the `--normalize` idea, made tour-safe). Off by
    /// default; deep tours want it on — a fixed cycle aliases the ~1e5–1e6 smooth-iter field into
    /// per-pixel confetti past ~1e50×.
    #[serde(default)]
    normalize: Option<bool>,
    /// `[render.coloring]`: the tour's coloring, by the keys a view carries (`coloring_fields`):
    /// the method, the stripe, the trap, the light, the glow, Duotone or Binary. Each key it names
    /// replaces the viewer's setting for the tour; the rest are the viewer's. Unlike this table,
    /// it refuses a key it does not know.
    #[serde(default)]
    coloring: Option<toml::Table>,
}

/// A named coordinate — kills the 120-digit duplication when several keyframes and annotations
/// share a dive center, and doubles as an editor's location picker.
#[derive(Deserialize, Clone)]
struct LocationFile {
    id: String,
    re: String,
    im: String,
    /// Default magnification for keyframes that name this location without their own `zoom`.
    #[serde(default)]
    zoom: Option<NumOrStr>,
    /// Preview image path, relative to the script (reserved: generated by the app's thumbnail
    /// cache; not read by the player).
    #[serde(default)]
    #[allow(dead_code)]
    thumb: Option<String>,
    /// Free-text note for the author (ignored).
    #[serde(default)]
    #[allow(dead_code)]
    note: Option<String>,
}

/// A named palette: a built-in preset by name/index, or explicit gradient stops.
#[derive(Deserialize, Clone)]
struct PaletteFile {
    id: String,
    /// Built-in preset name (e.g. "Ember") or index.
    #[serde(default)]
    preset: Option<String>,
    /// Explicit gradient stops, ascending by `at` (0..1).
    #[serde(default)]
    stops: Vec<StopFile>,
}

/// One gradient stop: `{ at = 0.4, color = "#e04c0a" }`.
#[derive(Deserialize, Clone)]
struct StopFile {
    at: f64,
    color: String,
}

/// A chapter of the timeline.
#[derive(Deserialize, Clone)]
struct SegmentFile {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    title: Option<String>,
    /// Absolute start time (seconds); the chapter runs to the next segment's `t` (or the end).
    #[serde(default)]
    t: f64,
}

/// A timed overlay. One array for all kinds so an editor sees a single track list and new kinds
/// are additive rather than a new top-level array each time.
#[derive(Deserialize, Clone)]
struct AnnotationFile {
    /// `caption`, `callout`, or `spotlight`.
    kind: String,
    #[serde(default)]
    #[allow(dead_code)]
    id: Option<String>,
    /// When it appears (absolute seconds).
    #[serde(default)]
    t: f64,
    /// How long it stays; 0 or omitted ⇒ until the tour ends.
    #[serde(default)]
    secs: f64,
    /// Fade in/out time (seconds) at each end. Default 0.4.
    #[serde(default)]
    fade: Option<f64>,
    // --- caption / callout ---
    /// The text to show (supports `\n` for multiple lines). Required for captions and callouts.
    #[serde(default)]
    text: Option<String>,
    /// Caption screen anchor: `top`, `center`, or `bottom` (default).
    #[serde(default)]
    pos: Option<String>,
    /// Font size in points.
    #[serde(default)]
    size: Option<f64>,
    // --- callout / spotlight anchor ---
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    re: Option<String>,
    #[serde(default)]
    im: Option<String>,
    // --- spotlight ---
    /// Circle radius as a fraction of the frame height (default 0.25).
    #[serde(default)]
    radius: Option<f64>,
    /// Soft-edge width as a fraction of the frame height (default 0.08).
    #[serde(default)]
    softness: Option<f64>,
    /// How dark outside the circle, 0..1 (default 0.7).
    #[serde(default)]
    dim: Option<f64>,
}

/// Where a caption sits on screen.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum CaptionPos {
    Top,
    Center,
    Bottom,
}

/// A resolved caption ready to draw.
pub(crate) struct Caption {
    pub(crate) text: String,
    pub(crate) start: f64,
    pub(crate) end: f64,
    pub(crate) fade: f64,
    pub(crate) pos: CaptionPos,
    pub(crate) size: f32,
}

fn fade_alpha(t: f64, start: f64, end: f64, fade: f64) -> f32 {
    if t < start || t > end {
        return 0.0;
    }
    // ⭐A zero fade is a CUT: shown in full from its first frame, gone exactly at its end — half-open,
    // so back-to-back captions [s, e) and [e, …) never both show and never both vanish. Through the
    // 1e-3 floor below it was invisible ON its first frame (and its last), so a run of fade-0 labels
    // refreshed every few frames flickered (the slices video, 2026-11-16: every third frame blank).
    if fade <= 0.0 {
        return if t < end { 1.0 } else { 0.0 };
    }
    let f = fade.max(1.0e-3);
    let a = ((t - start) / f).min(1.0);
    let b = ((end - t) / f).min(1.0);
    (a.min(b).clamp(0.0, 1.0)) as f32
}

impl Caption {
    /// Opacity (0..1) of this caption at tour time `t`, with eased fade in/out; 0 = not shown.
    pub(crate) fn alpha_at(&self, t: f64) -> f32 {
        fade_alpha(t, self.start, self.end, self.fade)
    }
}

/// A labeled marker anchored to a fractal coordinate — tracks the point as the view pans/zooms.
pub(crate) struct Callout {
    pub(crate) text: String,
    pub(crate) cx: fractadyne_core::BigFloat,
    pub(crate) cy: fractadyne_core::BigFloat,
    pub(crate) start: f64,
    pub(crate) end: f64,
    pub(crate) fade: f64,
    pub(crate) size: f32,
}

impl Callout {
    pub(crate) fn alpha_at(&self, t: f64) -> f32 {
        fade_alpha(t, self.start, self.end, self.fade)
    }
}

/// A spotlight vignette anchored to a fractal coordinate (dims everything outside a soft circle).
pub(crate) struct Spotlight {
    pub(crate) cx: fractadyne_core::BigFloat,
    pub(crate) cy: fractadyne_core::BigFloat,
    pub(crate) radius: f32,
    pub(crate) soft: f32,
    pub(crate) dim: f32,
    pub(crate) start: f64,
    pub(crate) end: f64,
    pub(crate) fade: f64,
}

impl Spotlight {
    pub(crate) fn alpha_at(&self, t: f64) -> f32 {
        fade_alpha(t, self.start, self.end, self.fade)
    }
}

/// The GPU vignette for the first spotlight active at tour time `t`, anchored via `vp` (so it
/// tracks its point + stays a constant on-screen size). Off (`on == 0`) when none is active.
pub(crate) fn vignette_for(spots: &[Spotlight], vp: &fractadyne_core::Viewport, t: f64) -> fractadyne_gpu::Vignette {
    for sp in spots {
        let a = sp.alpha_at(t);
        if a <= 0.0 {
            continue;
        }
        let (vpx, vpy) = vp.complex_to_pixel(&sp.cx, &sp.cy);
        return fractadyne_gpu::Vignette {
            on: 1,
            dim: sp.dim * a, // fade the dimming in/out with the window
            soft: sp.soft,
            center: [(vpx / vp.width_px) as f32, (vpy / vp.height_px) as f32],
            radius: sp.radius,
        };
    }
    fractadyne_gpu::Vignette::default()
}

// ---- tour-render execution helpers (encode jobs, console status, overwrite prompt) ----

/// Eased fade opacity (0..1) for a timed annotation window `[start, end]` at tour time `t`.
/// `(width, height)` of a COMPLETE PNG, or `None` if the file is missing, malformed, or truncated.
///
/// Reads only the head and tail: the 8-byte signature, the `IHDR` dimensions that follow it, and
/// the 12-byte `IEND` trailer that a writer emits last. That trailer is the point — a file cut off
/// by a full disk or a killed process has everything except its ending, so its absence is the
/// signal, and checking it costs two seeks rather than decoding a 4K image.
pub(crate) fn png_frame_size(path: &std::path::Path) -> Option<(u32, u32)> {
    use std::io::{Read, Seek, SeekFrom};
    const MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    // 8 magic + 8 (IHDR length+type) + 8 (w,h) = 24, and a 12-byte IEND cannot overlap them.
    const IEND: [u8; 8] = [0, 0, 0, 0, b'I', b'E', b'N', b'D'];
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len < 24 + 12 {
        return None;
    }
    let mut head = [0u8; 24];
    f.read_exact(&mut head).ok()?;
    if head[..8] != MAGIC || &head[12..16] != b"IHDR" {
        return None;
    }
    f.seek(SeekFrom::End(-12)).ok()?;
    let mut tail = [0u8; 8];
    f.read_exact(&mut tail).ok()?;
    if tail != IEND {
        return None;
    }
    let w = u32::from_be_bytes([head[16], head[17], head[18], head[19]]);
    let h = u32::from_be_bytes([head[20], head[21], head[22], head[23]]);
    (w > 0 && h > 0).then_some((w, h))
}

/// A finished tour frame handed to the background encoder pool for PNG compression.
struct EncodeJob {
    path: std::path::PathBuf,
    w: u32,
    h: u32,
    px: Vec<f32>,
    fi: u64,
    /// This frame's view metadata, embedded in its PNG.
    meta: String,
    /// Wall time from the frame's start to its hand-off here (reference wait + render + overlays).
    render_ms: u64,
    /// Where this frame's reference came from (`fresh`, `cache`, `reused`), or `none` when no new
    /// one was installed for it (the previous frame's served).
    ref_src: &'static str,
}

/// The `--farm-child` report for a frame that is now on disk:
/// `frame-done index=N bytes=B sha256=HEX ms=M` — one line, `key=value` fields, so the render-client
/// process can forward it and the controller can verify the file it receives against the digest.
/// The digest is of the file as READ BACK, not of the bytes meant to be written, so it vouches for
/// what is actually there. A file that cannot be read back is reported as `frame-failed` instead.
pub(crate) fn frame_done_line(path: &std::path::Path, fi: u64, render_ms: u64, ref_src: &str) -> String {
    match std::fs::read(path) {
        Ok(bytes) => {
            let d = ring::digest::digest(&ring::digest::SHA256, &bytes);
            let hex: String = d.as_ref().iter().map(|b| format!("{b:02x}")).collect();
            format!("frame-done index={fi} bytes={} sha256={hex} ms={render_ms} ref={ref_src}", bytes.len())
        }
        Err(e) => format!("frame-failed index={fi} reason=\"read back: {e}\""),
    }
}

/// The user's answer to an overwrite prompt.
enum OverwriteChoice {
    /// Overwrite this file.
    Yes,
    /// Overwrite this file and all later collisions without asking again.
    YesAll,
    /// Keep the existing file (skip this frame).
    No,
    /// Abort the render.
    Quit,
}

/// Ask on the terminal whether to overwrite `path`: `[y]es / [a]ll / [n]o / [q]uit` (loops on
/// invalid input). If stdin isn't a terminal (piped / no console), returns an error pointing at
/// `--overwrite` instead of blocking — so an automated run never hangs waiting for a keypress.
fn prompt_overwrite(path: &std::path::Path) -> Result<OverwriteChoice, String> {
    use std::io::{BufRead, IsTerminal, Write};
    if !std::io::stdin().is_terminal() {
        return Err(format!(
            "{} already exists; pass --overwrite (or -y) to replace, or use an empty --out directory",
            path.display()
        ));
    }
    loop {
        print!("Overwrite {}? [y]es / [a]ll / [n]o / [q]uit: ", path.display());
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        if std::io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
            return Ok(OverwriteChoice::Quit); // EOF → treat as quit
        }
        match line.trim().to_ascii_lowercase().as_str() {
            "y" | "yes" => return Ok(OverwriteChoice::Yes),
            "a" | "all" | "ya" => return Ok(OverwriteChoice::YesAll),
            "n" | "no" => return Ok(OverwriteChoice::No),
            "q" | "quit" => return Ok(OverwriteChoice::Quit),
            _ => println!("  please enter y (yes), a (yes to all), n (no), or q (quit)"),
        }
    }
}

/// Pipe-safe progress line for the tour RENDER path. `println!` PANICS when stdout closes
/// ("failed printing to stdout: The pipe is being closed") — and the render usually runs as a
/// child process of the GUI with stdout piped, so the parent exiting mid-render used to KILL a
/// headless render that needed nothing from it (observed in a beta.45 crash report; the prime
/// suspect in the silent 4K death at frame 5682/9931). Progress is best-effort: write, ignore a
/// dead pipe, and mirror to the render log so a parentless child still leaves a trail on disk.
pub(crate) fn say(msg: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{msg}");
    crate::diag::log_line("render", msg);
}

/// On-disk render status marker: `<out_dir>/render-status.txt`. The 2026-08-08 4K render died
/// silently at frame 5682/9931 — no panic, no report, detected only by the session-global
/// unclean-exit marker — so the OUTPUT DIRECTORY itself now records the render's state:
/// `running` (with pid, so a live render is distinguishable from a corpse), then `complete` /
/// `canceled` / `failed: <why>`. A stale `running` whose pid is gone IS the silent-death
/// signature, diagnosable from the frames folder alone — and the Render Script dialog's planned
/// progress bar can read the same file. Best-effort by design: a full disk must not take down a
/// render that is otherwise succeeding.
pub(crate) fn write_render_status(out_dir: &std::path::Path, state: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!("{state}\npid {}\n{}\n", std::process::id(), crate::sysinfo::utc_string(now));
    let _ = std::fs::write(out_dir.join("render-status.txt"), line);
}

/// Assemble `<prefix>_%05d.png` in `out_dir` into `mp4` with ffmpeg, or say how to: the render's
/// closing message either way. A missing or failed ffmpeg never fails a render: its frames stand.
/// Shared by the single-GPU render and the local farm (`farm::local`).
pub(crate) fn assemble_mp4(out_dir: &std::path::Path, prefix: &str, fps: f64, mp4: Option<&std::path::Path>) -> String {
    let pattern = out_dir.join(format!("{prefix}_%05d.png"));
    // Optionally assemble the PNG sequence into an mp4 via ffmpeg (kept separate from the
    // frames so a failed/absent ffmpeg never loses the render).
    if let Some(mp4_path) = mp4 {
        // F-06: resolve ffmpeg to an absolute path (FRACTADYNE_FFMPEG override → PATH, never
        // cwd) and surface where it came from, so a surprising binary is visible before it runs.
        let Some(ffmpeg) = crate::exec_resolve::external("ffmpeg") else {
            return format!(
                "Could not find ffmpeg (set FRACTADYNE_FFMPEG or add it to PATH); frames are \
                 intact. Assemble:\n  ffmpeg -framerate {fps} -i {} -c:v libx264 -pix_fmt \
                 yuv420p {}",
                pattern.display(),
                mp4_path.display()
            );
        };
        say(&format!(
            "Encoding → {} (ffmpeg: {})…",
            mp4_path.display(),
            ffmpeg.display()
        ));
        let enc = std::time::Instant::now();
        // `-vf pad…` rounds the frame up to even dimensions (yuv420p/H.264 requires it) without
        // resampling; `-crf 18` is visually near-lossless.
        let status = std::process::Command::new(&ffmpeg)
            .arg("-y")
            .arg("-hide_banner")
            .args(["-framerate", &format!("{fps}")])
            .arg("-i")
            .arg(&pattern)
            .args(["-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18"])
            .arg(mp4_path)
            .status();
        match status {
            Ok(s) if s.success() => {
                return format!(
                    "Encoded {} in {}.",
                    mp4_path.display(),
                    fmt_hms(enc.elapsed().as_secs_f64())
                );
            }
            Ok(s) => {
                return format!(
                    "ffmpeg exited with {s}; frames are intact. Assemble manually:\n  \
                     ffmpeg -framerate {fps} -i {} -c:v libx264 -pix_fmt yuv420p {}",
                    pattern.display(),
                    mp4_path.display()
                );
            }
            Err(e) => {
                return format!(
                    "Could not run ffmpeg ({e}); is it on your PATH? Frames are intact. Assemble:\n  \
                     ffmpeg -framerate {fps} -i {} -c:v libx264 -pix_fmt yuv420p {}",
                    pattern.display(),
                    mp4_path.display()
                );
            }
        }
    }
    format!(
        "Assemble into a video:\n  ffmpeg -framerate {fps} -i {} -c:v libx264 -pix_fmt yuv420p \
         tour.mp4\n(or re-run with --mp4 to do this automatically)",
        pattern.display()
    )
}

/// Format a duration in seconds as a compact `1h02m03s` / `2m03s` / `4.2s` string for progress logs.
pub(crate) fn fmt_hms(secs: f64) -> String {
    let s = secs.max(0.0);
    if s < 60.0 {
        return format!("{s:.1}s");
    }
    let total = s.round() as u64;
    let (h, m, sec) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}h{m:02}m{sec:02}s")
    } else {
        format!("{m}m{sec:02}s")
    }
}

#[derive(Deserialize, Clone, Default)]
struct KeyframeFile {
    /// Stable identity — reorder, undo, selection and cross-references all need one that isn't
    /// positional. Also what error messages name.
    #[serde(default)]
    id: Option<String>,
    /// **Absolute** time the camera arrives here (seconds from the start). The first keyframe
    /// defaults to 0; later ones must not arrive before the previous one's hold ends.
    #[serde(default)]
    t: Option<f64>,
    /// Named coordinate to sit on (see `[[location]]`), instead of inline `re`/`im`.
    #[serde(default)]
    location: Option<String>,
    /// Center, full-precision decimal or an expression (`-3/4`, `-0.5 + 0.25*cos(pi/4)`).
    /// Omit to inherit.
    #[serde(default)]
    re: Option<String>,
    #[serde(default)]
    im: Option<String>,
    /// Magnification, e.g. `2667` or `"6.5e94"`. Omit to inherit the previous keyframe's.
    #[serde(default)]
    zoom: Option<NumOrStr>,
    /// Exact iteration budget for frames at this keyframe (interpolated geometrically along the
    /// glide from the previous one). One script-wide number cannot serve both a 1.33× home view
    /// and a 1e94× dive; this is how a deep chapter asks for what it needs without making the
    /// shallow frames cost minutes each. Inherited forward until changed.
    #[serde(default)]
    max_iter: Option<u32>,
    /// Palette id (see `[[palette]]`), a preset name, or a preset index. Inherited forward.
    #[serde(default)]
    palette: Option<String>,
    #[serde(default)]
    fractal: Option<String>,
    /// A custom formula's step, as the Custom formula dialog takes it (`z = z^3 - p1*z + c`; a
    /// multi-line TOML string for several statements). Implies `fractal = "Custom"`; inherited
    /// forward like `fractal`. Each distinct formula is compiled once, when the script is read.
    #[serde(default)]
    formula: Option<String>,
    /// The formula's parameters p1, p2, … as `[re, im]` pairs. From format 4 they glide to the next
    /// keyframe's, where it has the same formula; before it they step at the keyframe.
    #[serde(default)]
    formula_params: Option<Vec<[f64; 2]>>,
    /// The formula's slice (format 5), as one line (`formula_slice::Slice::line`): what is tilted, the
    /// slope, the anchor and, for the start, where orbits start there. "" = none. New formula text
    /// starts with none.
    #[serde(default)]
    formula_slice: Option<String>,
    #[serde(default)]
    julia: Option<bool>,
    /// Easing for the glide arriving at this keyframe: `smooth` (default), `linear`, `smoother`,
    /// `in` (accelerate), or `out` (decelerate).
    #[serde(default)]
    ease: Option<String>,
    /// Seconds to hold (pause) at this keyframe before gliding to the next.
    #[serde(default)]
    hold: f64,
    /// How the picture ARRIVES here: `cut` (default — the camera simply jumps or glides),
    /// `fade` (rise from black), or `dissolve` (the previous picture stays put while this one
    /// rises through it). Occupies the first `transition_secs` after `t`, so absolute times
    /// upstream and downstream are untouched — inserting a transition can never desync narration.
    ///
    /// `dissolve` is meaningful at a CUT, where the outgoing picture is frozen and the incoming one
    /// rises through it. That is also why it is cheap: the outgoing side is a buffer we already
    /// have, not a second render.
    #[serde(default)]
    transition: Option<String>,
    /// How long the arrival transition takes (seconds). Default 0.6. Ignored for `cut`.
    #[serde(default)]
    transition_secs: Option<f64>,
    /// Fade to black over the LAST this-many seconds of this keyframe's hold. Independent of
    /// `transition`, so one keyframe can rise from black and a later one sink back into it — which
    /// is all "fade in and out" needs.
    #[serde(default)]
    fade_out_secs: Option<f64>,
    // --- discrete state (inherited forward until changed, like the center) ---
    /// Show the linked dual view (Mandelbrot + its Julia set side by side).
    #[serde(default)]
    dual: Option<bool>,
    /// Fraction of the width given to the LEFT (Mandelbrot) panel of the dual view, 0.15..0.85 —
    /// the same quantity the viewer drags the divider to set. INTERPOLATED along a glide, so a
    /// tour can widen the Julia panel while it explores it. Restored to the viewer's own divider
    /// position when the tour ends.
    #[serde(default)]
    dual_split: Option<f32>,
    /// Pin the Julia set's parameter `c` (the Mandelbrot point whose Julia set to show). Both
    /// components must be given to take effect.
    #[serde(default)]
    julia_re: Option<f64>,
    #[serde(default)]
    julia_im: Option<f64>,
    /// The dual view's Julia pane framed (format 12): its center, as `re`/`im` are written, its
    /// magnification as `zoom` is (1: four units tall, as the window's pane starts), and its rotation in
    /// degrees. INTERPOLATED along a glide as the camera is; inherited forward. Unstated, a rendered
    /// tour frames the pane as before (centered on 0, 3.2 units tall) and live playback leaves the
    /// window's pane where it is.
    #[serde(default)]
    julia_view_re: Option<String>,
    #[serde(default)]
    julia_view_im: Option<String>,
    #[serde(default)]
    julia_view_zoom: Option<NumOrStr>,
    #[serde(default)]
    julia_view_rotate: Option<f64>,
    /// Overlay the escape-time orbit (the path of z under iteration).
    #[serde(default)]
    orbits: Option<bool>,
    /// Show the minimap overview overlay (live playback; inherited forward until changed).
    /// Offline renders ignore it — the minimap is a navigation aid, not frame content. The
    /// viewer's own toggle is restored when the tour ends.
    #[serde(default)]
    minimap: Option<bool>,
    /// The point whose orbit to draw (when `orbits` is on). Both components required.
    #[serde(default)]
    orbit_re: Option<f64>,
    #[serde(default)]
    orbit_im: Option<f64>,
    /// How many steps of the orbit to draw (format 10). INTERPOLATED, so it can draw itself on.
    #[serde(default)]
    orbit_steps: Option<f64>,
    /// How many orbits to draw (format 10), from the orbit point to `orbit_to`.
    #[serde(default)]
    orbit_count: Option<u32>,
    /// The last of several orbits' point (format 10), `[RE, IM]`. INTERPOLATED.
    #[serde(default)]
    orbit_to: Option<[f64; 2]>,
    /// `"path"` or `"dots"` (format 10).
    #[serde(default)]
    orbit_style: Option<String>,
    /// Whether the same orbits without the masses show too, faint (format 10).
    #[serde(default)]
    orbit_unbent: Option<bool>,
    // --- L-systems (with `fractal = "L-system"`; inherited forward) ---
    /// The L-system shown: a library name (`"Heighway dragon"`) or the system's text.
    #[serde(default)]
    lsystem: Option<String>,
    /// An L-system's order: a number fixes it, `"auto"` lets it follow the zoom (the default).
    #[serde(default)]
    order: Option<NumOrStr>,
    /// An L-system's angle, degrees — INTERPOLATED along a glide, so the curve morphs as it turns.
    #[serde(default)]
    angle: Option<f64>,
    /// How much of an L-system is drawn, 0 to 1 — INTERPOLATED, so the curve draws itself on.
    #[serde(default)]
    draw: Option<f64>,
    // --- the wave traps' phase (user 2026-11-25: render the sine wave's phase turning) ---
    /// The trap's phase here, degrees (the sine wave's and the square wave's, `[render.coloring]`
    /// `trap_phase`) — INTERPOLATED along a glide and never wrapped, so 0 here and 360 at the next
    /// keyframe turn the wave once through. Inherited forward; while stated it overrides the
    /// coloring's phase.
    #[serde(default)]
    trap_phase: Option<f64>,
    /// The inside's own trap's phase, as `trap_phase`.
    #[serde(default)]
    interior_trap_phase: Option<f64>,
    // --- the view's rotation (design/view-rotation.md) ---
    /// The view's rotation here, degrees, positive turning the picture counterclockwise:
    /// INTERPOLATED along a glide and never wrapped, so 0 here and 360 at the next keyframe turn the
    /// picture once around. Inherited forward from 0 (unturned).
    #[serde(default)]
    rotate: Option<f64>,
    /// The palette's offset here (format 6), in palette cycles: INTERPOLATED along a glide and
    /// never wrapped, so 0 here and 2 at the next keyframe run the colors twice through their bands
    /// (color cycling). Inherited forward; while stated it overrides the coloring's offset.
    #[serde(default)]
    palette_offset: Option<f64>,
    /// The coloring from here on (format 6): `[render.coloring]`'s keys, each replacing the setting
    /// when the camera arrives here and inherited forward until a later keyframe changes it.
    #[serde(default)]
    coloring: Option<toml::Table>,
    // --- the masses (design/masses.md §15) ---
    /// The masses here (format 7): each `[X, Y, PULL, SWIRL, SOFT]` (three to five numbers, as
    /// `--mass` takes them) and from format 9 `[.., VX, VY, PIN]` (their motion's start velocity and
    /// pin, §18), at most four; `[]` for none. INTERPOLATED along a glide to the next keyframe's when
    /// it has as many under the same falloff (and pins), else stepped at the keyframe. Inherited
    /// forward from none.
    #[serde(default)]
    masses: Option<Vec<Vec<f64>>>,
    /// How far along the masses' motion is here (format 9, design/masses.md §18), 0 to 1000.
    /// INTERPOLATED as the masses are, so two keyframes play the motion between their times;
    /// inherited forward from 0.
    #[serde(default)]
    masses_time: Option<f64>,
    /// Whether a marker shows where each mass is (format 9), from here on.
    #[serde(default)]
    mass_markers: Option<bool>,
    /// The distortion grid's strength here (format 9), 0 for none, gliding.
    #[serde(default)]
    mass_grid: Option<f64>,
    /// Whether the masses' trails show (format 12, design/masses.md §21), from here on; and how: their
    /// colors (`"white"`, `"picture"` or a palette), their fade toward the tail and their width (both
    /// gliding), and whether they thin like a comet. Each inherited forward.
    #[serde(default)]
    mass_trails: Option<bool>,
    #[serde(default)]
    mass_trail_colors: Option<String>,
    #[serde(default)]
    mass_trail_fade: Option<f64>,
    #[serde(default)]
    mass_trail_width: Option<f64>,
    #[serde(default)]
    mass_trail_comet: Option<bool>,
    /// A ready-made motion's masses here (format 9): `binary`, `planet`, `rosette`, `triangle` or
    /// `eight`, in place of `masses` and `masses_falloff`.
    #[serde(default)]
    masses_preset: Option<String>,
    /// How their pull falls off (format 7): 1 for 1/r, 2 for 1/r². Inherited forward from 1.
    #[serde(default)]
    masses_falloff: Option<u8>,
    /// The momentum an orbit keeps of its last pull (format 8, design/masses.md §17), 0 to 0.95.
    /// INTERPOLATED as the masses are; inherited forward from 0.
    #[serde(default)]
    masses_momentum: Option<f64>,
    // --- the mirrors and lenses (design/optics.md step 5) ---
    /// The mirrors and lenses here (format 11): each as `--element` takes it (`masses_text::parse_element`),
    /// at most four; `[]` for none. INTERPOLATED along a glide to the next keyframe's when it has as
    /// many of the same kinds and sides ([`optics_between`]), else stepped at the keyframe. Inherited
    /// forward from none.
    #[serde(default)]
    elements: Option<Vec<String>>,
    /// Their softness here (format 11), 0 (hard edges) to 1. INTERPOLATED as the elements are;
    /// inherited forward from the default.
    #[serde(default)]
    elements_softness: Option<f64>,
}

/// A keyframe's masses (format 7, design/masses.md §15): each `[X, Y, PULL, SWIRL, SOFT]`, three to
/// five numbers as `--mass` takes them, or from format 9 seven or eight with the motion's start
/// velocity and pin (§18), at most `MASSES_MAX`, every number finite, the softness at least `SOFT_MIN`
/// and a pin 0 or 1; the motion's time `t`; `None` for an empty list. Refused rather than repaired, as
/// a tour's other numbers are: a tour is written to be played as written.
fn tour_masses(
    id: &str,
    list: &[Vec<f64>],
    falloff: fractadyne_core::masses::Falloff,
    momentum: f64,
    t: f64,
) -> Result<Option<fractadyne_core::masses::Masses>, String> {
    use fractadyne_core::masses::motion::{Body, Motion};
    use fractadyne_core::masses::{Mass, Masses, MASSES_MAX, SOFT_MIN};
    if list.len() > MASSES_MAX {
        return Err(format!(
            "keyframe {id}: {} masses; a picture takes at most {MASSES_MAX}",
            list.len()
        ));
    }
    let mut out = Vec::with_capacity(list.len());
    let mut motion = Motion {
        t,
        ..Motion::default()
    };
    for (n, v) in list.iter().enumerate() {
        if !(3..=8).contains(&v.len()) || v.len() == 6 {
            return Err(format!("keyframe {id}: mass {} is [X, Y, PULL] with SWIRL, SOFT, then VX, VY (its start velocity) and PIN if wanted, not {} numbers", n + 1, v.len()));
        }
        if v.get(7).is_some_and(|&p| p != 0.0 && p != 1.0) {
            return Err(format!(
                "keyframe {id}: mass {}'s PIN is 1 (pinned) or 0, not {}",
                n + 1,
                v[7]
            ));
        }
        if v.len() > 5 {
            motion.bodies[n] = Body {
                vx: v[5],
                vy: v[6],
                pinned: v.get(7) == Some(&1.0),
            };
        }
        if v.iter().any(|x| !x.is_finite()) {
            return Err(format!(
                "keyframe {id}: mass {} has a setting that is not a finite number",
                n + 1
            ));
        }
        let m = Mass {
            x: v[0],
            y: v[1],
            pull: v[2],
            swirl: v.get(3).copied().unwrap_or(0.0),
            soft: v.get(4).copied().unwrap_or(Mass::NEW.soft),
        };
        if m.soft < SOFT_MIN {
            return Err(format!(
                "keyframe {id}: mass {}'s softness {} is below {SOFT_MIN}",
                n + 1,
                m.soft
            ));
        }
        out.push(m);
    }
    Ok((!out.is_empty()).then(|| Masses::new(out, falloff, momentum).with_motion(motion)))
}

/// A keyframe's list of the masses in force, as a keyframe writes them: `[X, Y, PULL, SWIRL, SOFT]`,
/// with `VX, VY, PIN` when they move.
fn tour_mass_numbers(m: &fractadyne_core::masses::Masses) -> Vec<Vec<f64>> {
    let bodies = m.motion().bodies;
    m.list()
        .iter()
        .zip(bodies)
        .map(|(m, b)| {
            let mut v = vec![m.x, m.y, m.pull, m.swirl, m.soft];
            if bodies.iter().any(|b| !b.is_default()) {
                v.extend([b.vx, b.vy, f64::from(u8::from(b.pinned))]);
            }
            v
        })
        .collect()
}

/// A keyframe's mirrors and lenses (format 11), each as `--element` takes it, at most four. Refused
/// rather than repaired, as a tour's other numbers are: a value `Element::held` would change (a number
/// that is not finite, ends together, a bulge, focal length or half-width out of its reach) says so.
fn tour_elements(
    id: &str,
    list: &[String],
) -> Result<Vec<fractadyne_core::optics::Element>, String> {
    use fractadyne_core::optics::ELEMENTS_MAX;
    if list.len() > ELEMENTS_MAX {
        return Err(format!(
            "keyframe {id}: {} mirrors and lenses; a picture takes at most {ELEMENTS_MAX}",
            list.len()
        ));
    }
    list.iter()
        .enumerate()
        .map(|(n, text)| {
            let e = crate::masses_text::parse_element(text)
                .map_err(|why| format!("keyframe {id}: element {} (\"{text}\"): {why}", n + 1))?;
            match e.held() {
                Some(h) if h == e => Ok(e),
                _ => Err(format!(
                    "keyframe {id}: element {} (\"{text}\"): every number finite, its two points more than {} apart, a bulge {} to {} in size, a focal length or half-width at least {}, a bounce from {} to {}",
                    n + 1,
                    fractadyne_core::optics::LENGTH_MIN,
                    fractadyne_core::optics::BULGE_MIN,
                    fractadyne_core::optics::BULGE_MAX,
                    fractadyne_core::optics::LENGTH_MIN,
                    fractadyne_core::optics::BOUNCE_MIN,
                    fractadyne_core::optics::BOUNCE_MAX
                )),
            }
        })
        .collect()
}

/// The mirrors and lenses `ease` of the way from `a` to `b` (0 is `a`): every place, bulge and
/// half-width, every strength and every mirror's bounce interpolated, a lens's power (1/focal length, so a converging lens
/// can glide through none into a spreading one), and the softness: `None` unless the two have as
/// many elements of the same kinds and sides, in order (then a tour steps them at the keyframe).
pub(crate) fn optics_between(
    a: &fractadyne_core::optics::Optics,
    b: &fractadyne_core::optics::Optics,
    ease: f64,
) -> Option<fractadyne_core::optics::Optics> {
    use fractadyne_core::optics::{Element, Optics, Shape};
    if a.list().len() != b.list().len() {
        return None;
    }
    let l = |x: f64, y: f64| x + (y - x) * ease;
    let mut list = Vec::with_capacity(a.list().len());
    for (p, q) in a.list().iter().zip(b.list()) {
        if p.side != q.side {
            return None;
        }
        let shape = match (p.shape, q.shape) {
            (
                Shape::Line { ax, ay, bx, by },
                Shape::Line {
                    ax: ax2,
                    ay: ay2,
                    bx: bx2,
                    by: by2,
                },
            ) => Shape::Line {
                ax: l(ax, ax2),
                ay: l(ay, ay2),
                bx: l(bx, bx2),
                by: l(by, by2),
            },
            (
                Shape::Lens {
                    ax,
                    ay,
                    bx,
                    by,
                    focal,
                },
                Shape::Lens {
                    ax: ax2,
                    ay: ay2,
                    bx: bx2,
                    by: by2,
                    focal: f2,
                },
            ) => {
                // The power glides; at a keyframe (and between equal ones) the focal length as given.
                let power = l(1.0 / focal, 1.0 / f2);
                let focal = if ease == 0.0 || focal == f2 {
                    focal
                } else if power == 0.0 {
                    f64::MAX
                } else {
                    1.0 / power
                };
                Shape::Lens {
                    ax: l(ax, ax2),
                    ay: l(ay, ay2),
                    bx: l(bx, bx2),
                    by: l(by, by2),
                    focal,
                }
            }
            (
                Shape::Arc {
                    ax,
                    ay,
                    bx,
                    by,
                    bulge,
                },
                Shape::Arc {
                    ax: ax2,
                    ay: ay2,
                    bx: bx2,
                    by: by2,
                    bulge: g2,
                },
            ) => Shape::Arc {
                ax: l(ax, ax2),
                ay: l(ay, ay2),
                bx: l(bx, bx2),
                by: l(by, by2),
                bulge: l(bulge, g2),
            },
            (
                Shape::Parabola {
                    vx,
                    vy,
                    fx,
                    fy,
                    half,
                },
                Shape::Parabola {
                    vx: vx2,
                    vy: vy2,
                    fx: fx2,
                    fy: fy2,
                    half: h2,
                },
            ) => Shape::Parabola {
                vx: l(vx, vx2),
                vy: l(vy, vy2),
                fx: l(fx, fx2),
                fy: l(fy, fy2),
                half: l(half, h2),
            },
            _ => return None,
        };
        list.push(Element {
            shape,
            strength: l(p.strength, q.strength),
            side: p.side,
            bounce: l(p.bounce, q.bounce),
        });
    }
    Some(Optics::new(list, l(a.softness(), b.softness())))
}

/// The masses and their mirrors and lenses `ease` of the way from `a` to `b` (0 is `a`): each part
/// that can glide glides ([`pulls_between`], [`optics_between`]), the other stays `a`'s to the
/// keyframe; `None` when neither can (then a tour steps them at the keyframe).
pub(crate) fn masses_between(
    a: &fractadyne_core::masses::Masses,
    b: &fractadyne_core::masses::Masses,
    ease: f64,
) -> Option<fractadyne_core::masses::Masses> {
    let optics = optics_between(a.optics(), b.optics(), ease);
    let pulls = pulls_between(a, b, ease);
    if optics.is_none() && pulls.is_none() {
        return None;
    }
    Some(
        pulls
            .unwrap_or_else(|| a.clone())
            .with_optics(optics.unwrap_or_else(|| a.optics().clone())),
    )
}

/// The masses `ease` of the way from `a` to `b` (0 is `a`), each setting interpolated, the momentum,
/// the motion's start velocities and its time too: `None` unless the two have as many masses under
/// the same falloff with the same pins (then a tour steps them at the keyframe). Without elements.
fn pulls_between(
    a: &fractadyne_core::masses::Masses,
    b: &fractadyne_core::masses::Masses,
    ease: f64,
) -> Option<fractadyne_core::masses::Masses> {
    use fractadyne_core::masses::motion::{Body, Motion};
    use fractadyne_core::masses::{Mass, Masses};
    let (ma, mb) = (a.motion(), b.motion());
    let n = a.list().len();
    if n != b.list().len()
        || a.falloff != b.falloff
        || ma.bodies[..n]
            .iter()
            .zip(&mb.bodies[..n])
            .any(|(p, q)| p.pinned != q.pinned)
    {
        return None;
    }
    let l = |x: f64, y: f64| x + (y - x) * ease;
    let list = a.list().iter().zip(b.list()).map(|(p, q)| Mass {
        x: l(p.x, q.x),
        y: l(p.y, q.y),
        pull: l(p.pull, q.pull),
        swirl: l(p.swirl, q.swirl),
        soft: l(p.soft, q.soft),
    });
    let mut bodies = ma.bodies;
    for (o, q) in bodies.iter_mut().zip(&mb.bodies).take(n) {
        *o = Body {
            vx: l(o.vx, q.vx),
            vy: l(o.vy, q.vy),
            ..*o
        };
    }
    let motion = Motion {
        bodies,
        t: l(ma.t, mb.t),
    };
    Some(Masses::new(list, a.falloff, l(a.momentum(), b.momentum())).with_motion(motion))
}

/// The wave traps' phases a keyframe states, inherited forward, in degrees and unwrapped (`None`:
/// the coloring's own): the trap's and the inside's own trap's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TrapPhases {
    pub(crate) trap: Option<f64>,
    pub(crate) inside: Option<f64>,
}

impl TrapPhases {
    /// The phases `ease` of the way from `self` to `b`, where both state one.
    fn lerp(self, b: TrapPhases, ease: f64) -> TrapPhases {
        let mix = |x: Option<f64>, y: Option<f64>| match (x, y) {
            (Some(x), Some(y)) => Some(x + (y - x) * ease),
            (x, _) => x,
        };
        TrapPhases { trap: mix(self.trap, b.trap), inside: mix(self.inside, b.inside) }
    }

    /// Put these phases on the trap's placement and the inside's own, wrapped into [-180, 180) (in
    /// f64, so a phase of many turns keeps its fraction). A shape without a phase ignores it.
    pub(crate) fn apply(self, trap: &mut crate::TrapPlace, inside: &mut crate::TrapPlace) {
        let wrap = |d: f64| fractadyne_core::coloring::wrap_degrees(((d + 180.0).rem_euclid(360.0) - 180.0) as f32);
        if let Some(d) = self.trap {
            trap.phase = wrap(d);
        }
        if let Some(d) = self.inside {
            inside.phase = wrap(d);
        }
    }
}

/// The largest phase a keyframe may state, in degrees either way: a thousand turns.
const TRAP_PHASE_MAX: f64 = 360_000.0;

/// The largest rotation a keyframe may state, in degrees either way: a thousand turns.
const ROTATE_MAX: f64 = 360_000.0;

/// The largest palette offset a keyframe may state, in palette cycles either way.
const PALETTE_OFFSET_MAX: f64 = 1_000.0;

/// The palette offset a sampled frame puts on the coloring: `cycles` wrapped into [0, 2), in f64,
/// so an offset many cycles long keeps its fraction. Two cycles, not one: a mirrored palette
/// (`wrap = "mirror"`) repeats every two, a repeated one every one.
pub(crate) fn palette_offset_wrapped(cycles: f64) -> f32 {
    cycles.rem_euclid(2.0) as f32
}

/// A keyframe's L-system state, inherited forward: the system (`None`: the one shown), its order
/// (`None`: it follows the zoom), its angle (`None`: the system's), how much of it is drawn.
#[derive(Clone, Default)]
pub(crate) struct LsTour {
    pub(crate) system: Option<std::sync::Arc<fractadyne_core::lsystem::LSystem>>,
    pub(crate) order: Option<u32>,
    pub(crate) angle: Option<f64>,
    pub(crate) draw: Option<f32>,
}

// ---------------------------------------------------------------------------------------------
// Tour-script schema reference (single source of truth for TOURS.md).
//
// This table sits next to the serde structs above and mirrors their fields. `--dump-tour-schema`
// renders it to Markdown (→ TOURS.md), and the `tour_schema_doc_current` test fails if the checked-
// in TOURS.md drifts from it — so the docs regenerate from here and can't silently rot.
// ---------------------------------------------------------------------------------------------

/// One documented field of a tour-script table.
struct SchemaField {
    name: &'static str,
    ty: &'static str,
    default: &'static str,
    doc: &'static str,
}

/// One documented TOML table in the tour schema (top level or a `[[repeatable]]`).
struct SchemaTable {
    toml: &'static str,
    repeatable: bool,
    summary: &'static str,
    fields: &'static [SchemaField],
}

const TOUR_SCHEMA: &[SchemaTable] = &[
    SchemaTable {
        toml: "(top level)",
        repeatable: false,
        summary: "Script-wide settings.",
        fields: &[
            SchemaField { name: "format_version", ty: "int", default: "(required)", doc: "Schema version the script targets: 12 (11 down to 2 still play: before 12 they may not frame the Julia pane (`julia_view_*`) or draw the masses' trails (`mass_trail*`), before 11 place `elements`, before 10 say how the orbit is drawn, before 9 set the masses moving, before 8 set `masses_momentum`, before 7 place `masses`, before 6 use a keyframe's `coloring`, before 5 `formula_slice`, 3's and 2's `formula_params` step at each keyframe instead of gliding, and 2's `[render.coloring] light_angle` is read in radians). v1 scripts (cumulative `secs`, `mag`, separate caption/callout/spotlight arrays) are rejected with a migration message rather than mis-played. A version newer than this build warns that some annotations may not render." },
            SchemaField { name: "name", ty: "string", default: "\"\"", doc: "Display name (shown in render progress and the end-of-script toast)." },
            SchemaField { name: "loop", ty: "bool", default: "false", doc: "Loop the tour during live playback (Tools -> Play tour)." },
            SchemaField { name: "render", ty: "[render]", default: "{}", doc: "How the tour is meant to be rendered — see below." },
            SchemaField { name: "playback", ty: "[playback]", default: "{}", doc: "How the tour behaves in the LIVE view — see below." },
            SchemaField { name: "location", ty: "[[location]]", default: "[]", doc: "Named coordinates, referenced by `location = \"id\"`." },
            SchemaField { name: "palette", ty: "[[palette]]", default: "[]", doc: "Named palettes, referenced by a keyframe's `palette = \"id\"`." },
            SchemaField { name: "segment", ty: "[[segment]]", default: "[]", doc: "Chapters, so one can be rendered in isolation (`--segment`)." },
            SchemaField { name: "keyframe", ty: "[[keyframe]]", default: "[]", doc: "The camera path (at least one required) — see below." },
            SchemaField { name: "annotation", ty: "[[annotation]]", default: "[]", doc: "Timed overlays of every kind (caption / callout / spotlight) — see below." },
            SchemaField { name: "editor", ty: "table", default: "(unset)", doc: "Reserved for editor-only state (selection, timeline zoom). Parsed and ignored by the player." },
        ],
    },
    SchemaTable {
        toml: "[render]",
        repeatable: false,
        summary: "Output settings, so `--render-tour x.toml` with no flags reproduces the intended render. Every field is overridden by the matching CLI flag when one is given.",
        fields: &[
            SchemaField { name: "size", ty: "string", default: "(CLI, else 1280x720)", doc: "Frame size, \"WIDTHxHEIGHT\" or a bare width (16:9 height)." },
            SchemaField { name: "fps", ty: "float", default: "(CLI, else 30)", doc: "Frames per second of the rendered sequence." },
            SchemaField { name: "ss", ty: "int", default: "(CLI, else 1)", doc: "Supersampling factor (2 = 2x2 samples per pixel)." },
            SchemaField { name: "prefix", ty: "string", default: "(script file stem)", doc: "Frame-name prefix: frames are written <prefix>_00000.png." },
            SchemaField { name: "out", ty: "string", default: "(CLI, else \"frames\")", doc: "Output directory for the frame sequence, relative to the working directory." },
            SchemaField { name: "mp4", ty: "bool | string", default: "false", doc: "Assemble the frames into an H.264 mp4 with ffmpeg afterwards; a string names the file." },
            SchemaField { name: "max_iter", ty: "int", default: "(session, min 500000)", doc: "Iteration budget for frames whose keyframes don't state their own. Deep tours SHOULD set a per-keyframe budget instead: the depth formula under-budgets hard fields badly (a Misiurewicz spar gets ~46k at 1e61x where it needs 222k), and every frame there renders flat." },
            SchemaField { name: "auto_iter", ty: "bool", default: "true", doc: "Whether this `max_iter` is a base that still scales with depth (true) or an exact count used as-is (false). Per-keyframe budgets are always exact." },
            SchemaField { name: "show_location", ty: "bool", default: "false", doc: "Burn a zoom-level + coordinate HUD into every frame (same as the --show-location CLI flag)." },
            SchemaField { name: "normalize", ty: "bool", default: "false", doc: "Auto-normalize the palette cycle to the escape-value range (the smooth method only; the others are not colored by the escape count). Deep tours need it — past ~1e50x a fixed cycle aliases the escape field into confetti. The range is TIME-KEYED: measured once at each keyframe's view (small fixed resolution, the keyframe's own iteration budget) and interpolated along the tour's time axis, so the mapping is identical in any render order, across --resume, across shards, and at any output size. (Colors up to ~40 Mpx/frame; above that the frame falls back to un-normalized with a logged warning, pending a tiled normalized color pass.)" },
        ],
    },
    SchemaTable {
        toml: "[playback]",
        repeatable: false,
        summary: "How the tour behaves during LIVE playback (Tools -> Play tour). None of this affects an offline render, which always computes every frame to completion.",
        fields: &[
            SchemaField { name: "pace", ty: "string", default: "adaptive", doc: "realtime = run on the wall clock and show whatever is ready (what a benchmark wants — the measurement IS what the machine got done in real time). adaptive = slow the tour while the reference pipeline lags, so a deep dive degrades in duration rather than into a stale blur. settled = adaptive, plus stop the clock at every keyframe HOLD until the view has actually resolved. Deep tours want settled: the live iteration budget only climbs on settled frames and needs more of them than a few seconds of hold provides, so without it the tour walks past its own destination while the screen is still starved." },
            SchemaField { name: "settle_timeout", ty: "float", default: "20", doc: "With pace = \"settled\": seconds a hold may wait for the view to resolve before giving up and moving on, so an unresolvable view cannot stall the tour forever." },
        ],
    },
    SchemaTable {
        toml: "[[location]]",
        repeatable: true,
        summary: "A named coordinate. Referenced by keyframes and annotations via `location = \"id\"`, so a 120-digit dive center is written once.",
        fields: &[
            SchemaField { name: "id", ty: "string", default: "(required)", doc: "Unique name used to reference this location." },
            SchemaField { name: "re", ty: "string", default: "(required)", doc: "Real part — full-precision decimal or an expression: exact rationals like (37+16i)/100, functions/constants/powers like -0.5 + 0.25*cos(pi/4) (radians)." },
            SchemaField { name: "im", ty: "string", default: "(required)", doc: "Imaginary part." },
            SchemaField { name: "zoom", ty: "float | string", default: "(unset)", doc: "Default magnification for keyframes that name this location without their own `zoom`." },
            SchemaField { name: "thumb", ty: "string", default: "(unset)", doc: "Preview image path relative to the script (reserved for editors; not read by the player)." },
            SchemaField { name: "note", ty: "string", default: "(unset)", doc: "Free-text note for the author (ignored)." },
        ],
    },
    SchemaTable {
        toml: "[[palette]]",
        repeatable: true,
        summary: "A named palette. A keyframe's `palette = \"id\"` selects it, and the coloring interpolates between keyframes — one mechanism covering static palettes, morphs, and cycling.",
        fields: &[
            SchemaField { name: "id", ty: "string", default: "(required)", doc: "Unique name used to reference this palette." },
            SchemaField { name: "preset", ty: "string", default: "(unset)", doc: "Built-in preset name (e.g. \"Ember\") or index. Either this or `stops` is required." },
            SchemaField { name: "stops", ty: "[{at, color}]", default: "[]", doc: "Explicit gradient stops ascending by `at` (0..1), colors as #rrggbb; up to 8." },
        ],
    },
    SchemaTable {
        toml: "[[segment]]",
        repeatable: true,
        summary: "A chapter of the timeline. `--segment NAME` renders (or plays) only that range, keeping the global frame numbering — so ten seconds of narration can be re-rendered without redoing the whole tour.",
        fields: &[
            SchemaField { name: "id", ty: "string", default: "(title)", doc: "Short name matched by --segment (case-insensitive; the 1-based index also works)." },
            SchemaField { name: "title", ty: "string", default: "(id)", doc: "Human-readable chapter title." },
            SchemaField { name: "t", ty: "float", default: "0", doc: "Absolute start time (seconds). The chapter runs to the next segment's `t`, or the end of the tour." },
        ],
    },
    SchemaTable {
        toml: "[[keyframe]]",
        repeatable: true,
        summary: "A camera waypoint. The view eases from the previous keyframe to this one, ARRIVING at absolute time `t`, then holds for `hold`. Everything except `t`/`hold`/`ease` inherits forward until changed, so a pure zoom-in needs only `t` and `zoom`.",
        fields: &[
            SchemaField { name: "id", ty: "string", default: "(index)", doc: "Stable identity for reordering, cross-references, and error messages." },
            SchemaField { name: "t", ty: "float", default: "0 (first) / (required)", doc: "ABSOLUTE second the camera arrives here. Must be >= the previous keyframe's t + hold. Absolute times mean inserting a keyframe can't desync downstream narration." },
            SchemaField { name: "hold", ty: "float", default: "0", doc: "Seconds to pause here before the next glide begins." },
            SchemaField { name: "ease", ty: "string", default: "smooth", doc: "Easing for the glide arriving here: smooth, linear, smoother, in (accelerate), or out (decelerate)." },
            SchemaField { name: "transition", ty: "string", default: "cut", doc: "How the picture ARRIVES here: cut (the camera simply jumps or glides), fade (rise from black), or dissolve (the previous picture stays frozen while this one rises through it — a crossfade at a cut). Occupies the first transition_secs after t, so upstream and downstream absolute times are untouched. dissolve needs SEQUENTIAL render order (it mixes with the preceding frame); under --order progressive it warns once and behaves as a cut." },
            SchemaField { name: "transition_secs", ty: "float", default: "0.6", doc: "How long the arrival transition takes. Clamped to this keyframe's hold — a transition still ramping when the next keyframe arrives would never complete. Ignored for cut." },
            SchemaField { name: "fade_out_secs", ty: "float", default: "0", doc: "Fade to black over the LAST this-many seconds of this keyframe's hold. Independent of transition, so one keyframe can rise from black and a later one sink back into it. When a short hold makes the two windows overlap, sinking wins." },
            SchemaField { name: "location", ty: "string", default: "(inherit)", doc: "Named coordinate to sit on (see [[location]]), instead of inline re/im." },
            SchemaField { name: "re", ty: "string", default: "(inherit)", doc: "Center, real part: full-precision decimal or an expression (rationals, functions, constants, ^). Omit to inherit (pure zoom)." },
            SchemaField { name: "im", ty: "string", default: "(inherit)", doc: "Center, imaginary part." },
            SchemaField { name: "zoom", ty: "float | string", default: "(inherit, else 1)", doc: "Magnification here, e.g. 2667 or \"6.5e94\". Strings carry depths past f64's ~1e308 ceiling." },
            SchemaField { name: "max_iter", ty: "int", default: "(inherit, else [render])", doc: "Exact iteration budget at this keyframe, interpolated geometrically along the glide. One script-wide number cannot serve both a 1.33x home view and a 1e94x dive." },
            SchemaField { name: "palette", ty: "string", default: "(inherit)", doc: "Palette id, preset id (`lunar-new-year`) or name, or an older preset number; interpolated between keyframes." },
            SchemaField { name: "fractal", ty: "string", default: "(inherit)", doc: "Fractal family name (e.g. \"Mandelbrot\", \"Burning Ship\"), or \"Custom\" with a formula." },
            SchemaField { name: "formula", ty: "string", default: "(inherit)", doc: "A custom formula's step, as the Custom formula dialog takes it (\"z = z^3 - p1*z + c\"; a multi-line string for several statements). Implies fractal = \"Custom\". Each distinct formula is compiled once, when the script is read." },
            SchemaField { name: "formula_params", ty: "array of [re, im]", default: "(inherit)", doc: "The formula's parameters p1, p2, ... e.g. [[0.5, 0.0]]. Given alone, they re-parameterize the inherited formula. From format 4 they are interpolated between keyframes with the same formula text, with the arriving keyframe's ease; where the text changes, and in formats 2 and 3, they step at the keyframe. A rendered tour draws every frame's own values. Live playback shows each value in a shallow view, but a deep one, where each value needs its own reference orbit, keeps its picture until the values stop." },
            SchemaField { name: "formula_slice", ty: "string", default: "(inherit)", doc: "The formula's slice (format 5): a tilted plane through its parameter space. \"p1;0.5,0;-0.75,0.1\" tilts p1 (any of p1 to p5 the formula uses) with the complex slope 0.5 through c = -0.75 + 0.1i, where p1 keeps its own value; \"start;0.5,0;0,0;0.1,0\" tilts where orbits start, 0.1 at c = 0. The slope and the start glide between keyframes with the same formula text, tilting the same thing through the same c; otherwise the formula steps. \"\" = no slice, as new formula text has." },
            SchemaField { name: "julia", ty: "bool", default: "(inherit)", doc: "Julia mode for the family." },
            SchemaField { name: "dual", ty: "bool", default: "(inherit)", doc: "Show the linked dual view (Mandelbrot + its Julia set side by side)." },
            SchemaField { name: "dual_split", ty: "float", default: "(inherit)", doc: "Fraction of the width given to the LEFT (Mandelbrot) panel of the dual view, 0.15..0.85 — what dragging the divider sets. Interpolated between keyframes; the viewer's own split is restored when the tour ends." },
            SchemaField { name: "julia_re", ty: "float", default: "(inherit)", doc: "Pin the Julia parameter c (real part). Both julia_re and julia_im are required; interpolated between keyframes." },
            SchemaField { name: "julia_im", ty: "float", default: "(inherit)", doc: "Julia parameter c (imaginary part)." },
            SchemaField { name: "julia_view_re", ty: "string", default: "(inherit, else 0)", doc: "The dual view's Julia pane: its center's real part (format 12), written as `re` is. With `julia_view_im`, `julia_view_zoom` and `julia_view_rotate`, the Julia pane is framed as the window's pane is when you pan, zoom and turn it, played live and in rendered frames, and it glides between keyframes as the camera does. A tour that never states any of them leaves the window's pane where it is and renders the pane centered on 0, 3.2 units tall." },
            SchemaField { name: "julia_view_im", ty: "string", default: "(inherit, else 0)", doc: "The Julia pane's center, imaginary part (format 12)." },
            SchemaField { name: "julia_view_zoom", ty: "float | string", default: "(inherit, else 1)", doc: "The Julia pane's magnification (format 12), as `zoom` is written: 1 is four units tall, the window's pane at its start. Glides in log space, as `zoom` does." },
            SchemaField { name: "julia_view_rotate", ty: "float, degrees", default: "(inherit, else 0)", doc: "The Julia pane's rotation (format 12), degrees, positive turning it counterclockwise. Glides unwrapped, as `rotate` does." },
            SchemaField { name: "orbits", ty: "bool", default: "(inherit)", doc: "Overlay the escape-time orbit (the path of z under iteration)." },
            SchemaField { name: "minimap", ty: "bool", default: "(inherit)", doc: "Show the minimap overview overlay (live playback only; offline renders ignore it). The viewer's own setting is restored when the tour ends." },
            SchemaField { name: "orbit_re", ty: "float", default: "(inherit)", doc: "The point whose orbit to draw, real part (both components required; interpolated)." },
            SchemaField { name: "orbit_im", ty: "float", default: "(inherit)", doc: "Orbit point imaginary part." },
            SchemaField { name: "orbit_steps", ty: "1 to 4000", default: "(inherit, else 96)", doc: "How many steps of the orbit to draw (format 10). Interpolated, so from 1 to 200 along a glide the orbit draws itself on, step by step." },
            SchemaField { name: "orbit_count", ty: "1 to 64", default: "(inherit, else 1)", doc: "How many orbits to draw at once (format 10), each in its own color, for points evenly spaced from the orbit point to `orbit_to`. In a Julia view each point is where an orbit starts." },
            SchemaField { name: "orbit_to", ty: "[re, im]", default: "(inherit)", doc: "The last of `orbit_count` orbits' point (format 10; interpolated)." },
            SchemaField { name: "orbit_style", ty: "\"path\" or \"dots\"", default: "(inherit, else \"path\")", doc: "How the orbits are drawn (format 10): \"path\" joins each step to the next, \"dots\" marks only where each step lands, for orbits of many steps that trace a curve." },
            SchemaField { name: "orbit_unbent", ty: "bool", default: "(inherit, else false)", doc: "Also draw the same orbits without the masses, faint and gray behind (format 10), to show how the masses bend them. With no masses acting there is nothing to compare and nothing more is drawn." },
            SchemaField { name: "lsystem", ty: "string", default: "(inherit, else the one shown)", doc: "With fractal = \"L-system\": a library name (\"Heighway dragon\") or the system's text (a multi-line string). An L-system keyframe needs re, im and zoom in its own coordinates (any zoom, below 1x included) — Tools > Tour from current view writes them." },
            SchemaField { name: "order", ty: "int or \"auto\"", default: "(inherit, else auto)", doc: "An L-system's order: a number fixes it; \"auto\" lets it follow the zoom. Stepped at the keyframe." },
            SchemaField { name: "angle", ty: "float", default: "(inherit, else the system's)", doc: "An L-system's angle, degrees; interpolated, so the curve morphs as it turns." },
            SchemaField { name: "draw", ty: "float", default: "(inherit, else 1)", doc: "How much of an L-system is drawn, 0 to 1, in the order the turtle draws it; interpolated, so the curve draws itself on." },
            SchemaField { name: "trap_phase", ty: "float, degrees", default: "(inherit, else the coloring's)", doc: "The wave trap's phase here (the sine wave's or the square wave's; `[render.coloring]` `trap_phase`), in degrees and never wrapped: interpolated along the glide, so 0 here and 360 at the next keyframe turn the wave once through, 720 twice. Two keyframes at the same place with `ease = \"linear\"` turn it evenly while the camera stays still (a hold keeps its keyframe's phase). Up to a thousand turns either way." },
            SchemaField { name: "interior_trap_phase", ty: "float, degrees", default: "(inherit, else the coloring's)", doc: "The inside's own trap's phase, as `trap_phase`." },
            SchemaField { name: "rotate", ty: "float, degrees", default: "(inherit, else 0)", doc: "The view's rotation here, in degrees, positive turning the picture counterclockwise, and never wrapped: interpolated along the glide, so 0 here and 360 at the next keyframe turn the picture once around. A tour that never states it plays unturned. Up to a thousand turns either way." },
            SchemaField { name: "palette_offset", ty: "float, palette cycles", default: "(inherit, else the coloring's)", doc: "The palette's offset here (format 6), in palette cycles and never wrapped: interpolated along the glide, so 0 here and 2 at the next keyframe run the colors twice through their bands (color cycling), and a negative step runs them the other way. Two keyframes at the same place with `ease = \"linear\"` cycle the colors evenly while the camera stays still (a hold keeps its keyframe's offset). Up to a thousand cycles either way." },
            SchemaField { name: "coloring", ty: "table", default: "(inherit, else [render.coloring])", doc: "The coloring from this keyframe on (format 6): any of `[render.coloring]`'s keys, as `coloring = { method = \"stripe\", stripe_freq = 6 }` or a `[keyframe.coloring]` table under it. Each key replaces the setting when the camera arrives here, and holds until a later keyframe changes it; a key no keyframe has named is `[render.coloring]`'s, else the viewer's. It steps rather than glides: `transition = \"dissolve\"` crossfades the change. The palette is `palette`'s." },
            SchemaField { name: "masses", ty: "array of [X, Y, PULL, SWIRL, SOFT, VX, VY, PIN]", default: "(inherit, else none)", doc: "The masses here (format 7), up to four, each as `--mass` takes it: where it sits, its pull (negative pushes), and if wanted its swirl and its softness (0.01 or more, default 0.05), as `masses = [[0.35, 0, 0.05, 0.02, 0.05], [-0.7, 0.45, -0.04]]`; from format 9 also VX and VY, its velocity where the masses start moving in each other's pull, and PIN, 1 to hold it in place (see `masses_time`). `[]` removes them. They glide to the next keyframe's where it has as many under the same falloff (and the same pins), so a tour can move a mass or turn its pull up; otherwise they change at the keyframe. The Mandelbrot set, the Multibrot sets, Burning Ship and their Julia sets only." },
            SchemaField { name: "masses_time", ty: "0 to 1000", default: "(inherit, else 0)", doc: "How far along the masses' motion the picture is (format 9): 0 where they start. Glides as the masses do, so two keyframes play the motion between their times; with `ease = \"linear\"` at a steady speed. The same time puts the masses in the same places on every machine." },
            SchemaField { name: "mass_markers", ty: "bool", default: "(inherit, else false)", doc: "Show a marker where each mass is (format 9), following it as it moves, played live and in rendered frames: a ring with a plus for a pull or a minus for a push, an arc round it that turns the way a swirl does, and four arrows that point the way the mass moves the orbits (in for a pull, out for a push, round for a swirl), twice as long at four times the strength. A marker weaker than 0.002 is fainter and a mass that does nothing has none, so one whose pull glides up from 0 fades in. Mirrors and lenses show too, each drawn as the window draws it (a one-way one hatched on the side it lets through, a lens with arrowheads), fainter when weaker. Shown shallower than about 1e13x." },
            SchemaField { name: "mass_grid", ty: "0 to 10", default: "(inherit, else 0)", doc: "Draw a grid bent the way the masses pull the plane, as Masses > Distortion grid does in the window, at this strength (format 9; 3 is the window's own; 0: none), played live and in rendered frames: it pinches in toward a pull, bulges away from a push and twists round a swirl. Glides, so from 0 to 3 it fades in flat and then bends. Its lines stay in their places in the plane, and as the camera moves in the ones between fade in. Shown shallower than about 1e13x." },
            SchemaField { name: "mass_trails", ty: "bool", default: "(inherit, else false)", doc: "Draw the path each mass took over its last 30 units of time (format 12), as Masses > Trails does in the window, played live and in rendered frames, under the markers. How they look: `mass_trail_colors`, `mass_trail_fade`, `mass_trail_width` and `mass_trail_comet`. Shown shallower than about 1e13x." },
            SchemaField { name: "mass_trail_colors", ty: "string", default: "(inherit, else \"white\")", doc: "What colors the trails (format 12): \"white\" (as the window's, three fifths covering the picture), \"picture\" (the picture's own palette) or a palette by id or name (`ice`, \"Ember\"). A palette runs along each trail from its start at the tail to its brightest color at the mass (the palettes are made to cycle, and most end where they start, dark), and covers the picture in full." },
            SchemaField { name: "mass_trail_fade", ty: "0 to 1", default: "(inherit, else 0)", doc: "How much each trail fades toward its tail (format 12): 0, not at all; 1, to nothing. Glides." },
            SchemaField { name: "mass_trail_width", ty: "0.5 to 16", default: "(inherit, else 1)", doc: "How wide the trails are (format 12), in the window's points; a rendered frame draws them at the markers' scale, twice that at 1080 lines. Glides." },
            SchemaField { name: "mass_trail_comet", ty: "bool", default: "(inherit, else false)", doc: "Draw each trail like a comet (format 12): `mass_trail_width` wide at the mass, thinning to nothing at its tail." },
            SchemaField { name: "masses_preset", ty: "string", default: "(none)", doc: "Masses already moving in each other's pull, in place of `masses` and `masses_falloff` (format 9): \"binary\" (two circling each other, back where they started after 17.9), \"planet\" (one circling a pinned sun, 20.0), \"rosette\" (the planet started slower: its orbit turns as it goes and never comes back), \"triangle\" (three turning as one, 18.9) or \"eight\" (three chasing each other round a figure eight, 22.7). A tour that plays one of those times from 0 can repeat without a jump." },
            SchemaField { name: "masses_falloff", ty: "1 or 2", default: "(inherit, else 1)", doc: "How the masses' pull falls off with distance (format 7): 1 as 1/r, 2 as 1/r² (sharper close in, shorter reaching)." },
            SchemaField { name: "masses_momentum", ty: "0 to 0.95", default: "(inherit, else 0)", doc: "How much of its last pull an orbit keeps (format 8): the pull builds up like a velocity, which spreads the masses' effect further and adds speckle. Glides as the masses do." },
            SchemaField { name: "elements", ty: "array of strings", default: "(inherit, else none)", doc: "Mirrors and lenses here (format 11), up to four, each as `--element` takes it: \"line,AX,AY,BX,BY\" (a flat mirror between two points), \"arc,AX,AY,BX,BY,BULGE\" (a mirror on a circle's arc: BULGE 1 is a half circle, negative bulges the other way), \"parabola,VX,VY,FX,FY,HALF\" (a parabolic mirror by its vertex, its focus and its half-width) or \"lens,AX,AY,BX,BY,FOCAL\" (a thin lens; a negative focal length spreads), then STRENGTH if wanted (0 to 1, default 1), for a mirror BOUNCE after it if wanted (-1 to 3, default 0: how hard an orbit leaves the mirror, 1 twice as fast, -1 sliding along it) and `front` or `back` for one that acts from one side only, letting orbits from the other through (the front of a line or lens is the left of the way from its first point to its second; of an arc or parabola, its hollow), as `elements = [\"parabola,-1.45,0,-0.95,0,0.9\", \"line,-1.05,0.55,-0.15,0.95,0.5,front\"]`. A step of an orbit that crosses one is turned there: mirrored, or bent by the lens. `[]` removes them. They glide to the next keyframe's where it has as many of the same kinds and sides (a lens's power, 1/FOCAL, glides), so a tour can move one or fade it in by its strength; otherwise they change at the keyframe. With masses, the masses bend each step first. The Mandelbrot set, the Multibrot sets, Burning Ship and their Julia sets only." },
            SchemaField { name: "elements_softness", ty: "0 to 1", default: "(inherit, else 0.25)", doc: "How softly the mirrors and lenses act (format 11): each turn fades in over this share of the way an orbit's step has flown since its last turn, and out toward an element's ends, so the picture has no seams; 0 gives hard edges, sharp and seamed. Glides as the elements do." },
        ],
    },
    SchemaTable {
        toml: "[[annotation]]",
        repeatable: true,
        summary: "A timed overlay, independent of the camera path. One array for every kind: an editor sees a single track list, and new kinds are additive.",
        fields: &[
            SchemaField { name: "kind", ty: "string", default: "(required)", doc: "caption (narration text), callout (label anchored to a coordinate, tracking it as the view moves), or spotlight (dim everything outside a soft circle)." },
            SchemaField { name: "id", ty: "string", default: "(index)", doc: "Stable identity for editors and cross-references." },
            SchemaField { name: "t", ty: "float", default: "0", doc: "When it appears (absolute seconds)." },
            SchemaField { name: "secs", ty: "float", default: "0 = until end", doc: "How long it stays (seconds); 0/omitted keeps it until the tour ends." },
            SchemaField { name: "fade", ty: "float", default: "0.4", doc: "Fade in/out time (seconds) at each end." },
            SchemaField { name: "text", ty: "string", default: "(caption/callout)", doc: "The text to show (supports \\n for multiple lines). Required for caption and callout." },
            SchemaField { name: "pos", ty: "string", default: "bottom", doc: "caption: screen anchor — top, center, or bottom." },
            SchemaField { name: "size", ty: "float", default: "22 / 18", doc: "Font size in points, scaled to the frame height (caption 22, callout 18)." },
            SchemaField { name: "location", ty: "string", default: "(unset)", doc: "callout/spotlight: named coordinate to anchor to, instead of re/im." },
            SchemaField { name: "re", ty: "string", default: "(unset)", doc: "callout/spotlight: anchor coordinate, real part." },
            SchemaField { name: "im", ty: "string", default: "(unset)", doc: "callout/spotlight: anchor coordinate, imaginary part." },
            SchemaField { name: "radius", ty: "float", default: "0.25", doc: "spotlight: circle radius as a fraction of the frame height." },
            SchemaField { name: "softness", ty: "float", default: "0.08", doc: "spotlight: soft-edge width as a fraction of the frame height." },
            SchemaField { name: "dim", ty: "float", default: "0.7", doc: "spotlight: how dark outside the circle (0..1)." },
        ],
    },
];

/// Render [`TOUR_SCHEMA`] (plus stable prose) to the Markdown of `TOURS.md`. Emitted by
/// `fractadyne --dump-tour-schema`; kept byte-identical to the checked-in file by a test.
pub(crate) fn tour_schema_markdown() -> String {
    let mut s = String::new();
    s.push_str(
        "<!-- Generated by `fractadyne --dump-tour-schema` from TOUR_SCHEMA in\n     \
         crates/fractadyne-app/src/scripting.rs. Do not edit by hand — edit the schema table\n     \
         there and regenerate (a test enforces this file matches). -->\n\n",
    );
    s.push_str("# Fractadyne tour scripts\n\n");
    s.push_str(
        "A **tour** is a TOML script describing an eased camera path — plus optional captions, \
         callouts, and spotlights — through a fractal. Play one live via **Tools -> Play tour...**, \
         or render it headless to a PNG frame sequence (and, with ffmpeg, straight to an mp4):\n\n",
    );
    s.push_str(
        "```sh\nfractadyne --render-tour my-tour.toml --size 1920x1080 --fps 30 --ss 2 --out frames --mp4\n```\n\n",
    );
    s.push_str(
        "Frames are written `<prefix>_00000.png` (prefix defaults to the script's file name; override \
         with `--prefix`). A script's `[render]` block supplies all of those settings, so a tour that \
         declares them renders correctly from `--render-tour x.toml` alone and CLI flags merely \
         override. `--segment NAME` renders just one `[[segment]]` chapter, keeping the global frame \
         numbering so the frames drop back into the full sequence. Ready-made examples live in \
         [`tours/`](tours/); run `fractadyne --help` for the full CLI.\n\n",
    );

    s.push_str("## Schema\n\n");
    for t in TOUR_SCHEMA {
        let heading = if t.repeatable {
            format!("### `{}` — repeatable\n\n", t.toml)
        } else {
            format!("### `{}`\n\n", t.toml)
        };
        s.push_str(&heading);
        s.push_str(t.summary);
        s.push_str("\n\n| Field | Type | Default | Description |\n|---|---|---|---|\n");
        for f in t.fields {
            s.push_str(&format!("| `{}` | {} | {} | {} |\n", f.name, f.ty, f.default, f.doc));
        }
        s.push('\n');
        if t.toml == "[render]" {
            // Generated from the coloring field table, so it lists exactly the keys a tour may set.
            s.push_str("### `[render.coloring]`\n\n");
            s.push_str(
                "The tour's coloring, by the keys a saved view (`.fdn`) carries. Each key it names replaces \
                 the viewer's setting for the tour, which hands the viewer's own coloring back when it \
                 ends; the rest stay the viewer's. A key it does not know, or a value out of range, stops \
                 the tour with an error.\n\n| Field | Type | Default | Description |\n|---|---|---|---|\n",
            );
            for f in &crate::coloring_fields::FIELDS {
                s.push_str(&format!("| `{}` | {} | {} | {} |\n", f.key, f.tour_type(), f.tour_default(), f.doc));
            }
            s.push('\n');
        }
    }

    s.push_str(
        "## Timeline\n\n\
         **Every time in a script is absolute seconds from the start.** A `[[keyframe]]`'s `t` is \
         when the camera *arrives* there; it then sits still for `hold` before easing toward the \
         next one, which must arrive no earlier than `t + hold`. Annotation `t` is when the overlay \
         appears, and `secs = 0` means \"until the tour ends\". At `--fps N` the tour renders \
         `round(total * N) + 1` frames.\n\n\
         Absolute times are what make a script editable: inserting or lengthening a keyframe leaves \
         every other element exactly where it was, instead of silently sliding all downstream \
         narration out of sync.\n\n\
         For deep dives, give the descent generous time, use `ease = \"in\"` / `\"out\"` at the ends \
         with `linear` for the cruise, and write magnifications past f64 range as strings \
         (`zoom = \"6.5e94\"`). Pan at low zoom *before* diving so the camera doesn't zoom through \
         the set's black interior. Give the deep keyframes their own `max_iter`: one script-wide \
         budget cannot serve both a 1.33x home view and a 1e94x dive.\n\n\
         **Live playback is not the same as a render.** An offline render computes every frame to \
         completion, however long that takes. The live view has a wall clock to keep up with, so it \
         bounds per-frame cost and raises its iteration budget adaptively over successive *settled* \
         frames — which at depth needs more of them than a few seconds of hold provides. A deep tour \
         meant to be WATCHED should therefore set `[playback] pace = \"settled\"`, which stops the \
         clock at each hold until the picture has actually resolved. Validate either path with \
         `--livetest` (live) or by rendering frames (offline).\n\n",
    );

    s.push_str(
        "## Example\n\n\
         ```toml\n\
         format_version = 4\n\
         name = \"Mini tour\"\n\n\
         [render]\n\
         size = \"1920x1080\"\n\
         fps = 30\n\
         ss = 2\n\n\
         [[location]]\n\
         id = \"seahorse\"\n\
         re = \"-0.743643887037158704752191506114774\"\n\
         im = \"0.131825904205311970493132056385139\"\n\n\
         [[keyframe]]            # overview — arrives at t=0, sits for 2s\n\
         id = \"home\"\n\
         t = 0\n\
         re = \"-0.5\"\n\
         im = \"0.0\"\n\
         zoom = 1\n\
         palette = \"Ember\"\n\
         max_iter = 2000\n\
         hold = 2\n\n\
         [[keyframe]]            # dive into Seahorse Valley, arriving at t=8\n\
         id = \"dive\"\n\
         t = 8\n\
         location = \"seahorse\"\n\
         zoom = \"1e6\"\n\
         max_iter = 20000\n\
         ease = \"in\"\n\
         hold = 3\n\n\
         [[annotation]]\n\
         kind = \"caption\"\n\
         text = \"Seahorse Valley\"\n\
         t = 8\n\
         secs = 4\n\
         pos = \"bottom\"\n\n\
         [[annotation]]\n\
         kind = \"spotlight\"\n\
         location = \"seahorse\"\n\
         radius = 0.28\n\
         t = 8\n\
         secs = 4\n\
         ```\n",
    );
    s
}

/// Easing curve for a keyframe glide segment.
#[derive(Clone, Copy)]
enum EaseKind {
    Linear,
    Smooth,
    Smoother,
    In,
    Out,
}

impl EaseKind {
    fn parse(s: Option<&str>) -> EaseKind {
        match s.map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("linear" | "line") => EaseKind::Linear,
            Some("smoother" | "smootherstep") => EaseKind::Smoother,
            Some("in" | "ease-in" | "accelerate") => EaseKind::In,
            Some("out" | "ease-out" | "decelerate") => EaseKind::Out,
            _ => EaseKind::Smooth, // smoothstep — the previous global default
        }
    }
    fn apply(self, u: f64) -> f64 {
        let u = u.clamp(0.0, 1.0);
        match self {
            EaseKind::Linear => u,
            EaseKind::Smooth => u * u * (3.0 - 2.0 * u),
            EaseKind::Smoother => u * u * u * (u * (u * 6.0 - 15.0) + 10.0),
            EaseKind::In => u * u,
            EaseKind::Out => 1.0 - (1.0 - u) * (1.0 - u),
        }
    }
}

/// Parse a magnification string into **log10 of the magnification**. Accepts a plain decimal
/// (`"1.33"`, `"2667"`) or scientific notation (`"6.5e94"`, `"1e1216"`), with an optional trailing
/// `x`/`×`. The exponent is handled symbolically rather than parsed into an f64, so depths past
/// f64's ~1e308 ceiling — the whole point of this app — survive.
fn parse_zoom_log10(s: &str) -> Result<f64, String> {
    let t = s.trim().trim_end_matches(['x', 'X', '\u{d7}']).trim();
    let (mant, exp) = match t.find(['e', 'E']) {
        Some(i) => (
            &t[..i],
            t[i + 1..]
                .trim()
                .parse::<f64>()
                .map_err(|_| format!("zoom \"{s}\": exponent is not a number"))?,
        ),
        None => (t, 0.0),
    };
    let m: f64 = mant
        .trim()
        .parse()
        .map_err(|_| format!("zoom \"{s}\": not a number"))?;
    if !(m.is_finite() && m > 0.0) {
        // A literal with 300+ integer digits overflows f64 — say so instead of rendering at 1x.
        return Err(format!(
            "zoom \"{s}\": magnification must be a positive finite number; write deep zooms in \
             scientific notation (e.g. \"6.5e94\")"
        ));
    }
    let l10 = m.log10() + exp;
    // BOUND the depth an untrusted script may ask for. Zoom is a string precisely so a tour can
    // go deeper than f64 — but the value sizes `precision_for_octaves`, which is the precision
    // EVERY center in the tour is then parsed at (and re-derived per frame in `Playback::sample`).
    // So an unbounded exponent is not a silly-zoom nuisance, it is an allocation vector: the
    // exponent itself is parsed as f64, so `zoom = "1e1e999"` yields an infinite log10, the octave
    // count saturates `as u64`, and astro-float is asked for a usize::MAX-bit BigFloat — the
    // process dies allocating before a single frame is drawn. Tours are the artifact people will
    // share on a forum, so this has to be a clean error, not an abort. The ceiling is far past
    // anything reachable: the deepest verified corpus location is ~4.6e1105x and the extreme-zoom
    // battery runs 1e21000x, against a limit of 1e1000000x (~3.3M octaves, ~415 KB per center).
    const MAX_ZOOM_LOG10: f64 = 1.0e6;
    if !l10.is_finite() || l10 > MAX_ZOOM_LOG10 {
        return Err(format!(
            "zoom \"{s}\": magnification is beyond this build's limit of 1e{MAX_ZOOM_LOG10:.0}x"
        ));
    }
    Ok(l10)
}

/// The resolved `[render]` block: what the script asks for. Every field is `None` when the script
/// is silent, so the CLI (or a built-in default) fills it in — see `TourRenderConfig::resolve`.
#[derive(Clone, Default)]
pub(crate) struct TourRender {
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) fps: Option<f64>,
    pub(crate) ss: Option<u32>,
    pub(crate) prefix: Option<String>,
    pub(crate) out: Option<std::path::PathBuf>,
    /// `Some(None)` = encode an mp4 at the default path; `Some(Some(p))` = at `p`.
    pub(crate) mp4: Option<Option<std::path::PathBuf>>,
    pub(crate) max_iter: Option<u32>,
    pub(crate) auto_iter: Option<bool>,
    pub(crate) show_location: bool,
    pub(crate) normalize: bool,
    /// `[render.coloring]`, checked: each `(key, value)` as a view writes it (`coloring_fields`).
    pub(crate) coloring: Vec<(String, String)>,
}

/// The tour-render flags exactly as the CLI gave them. `None` means "not specified": the script's
/// `[render]` block fills it in, and a built-in default fills what neither states — so
/// `--render-tour x.toml` alone reproduces the render the script intends, while any flag wins.
#[derive(Clone, Default)]
pub(crate) struct TourRenderConfig {
    pub(crate) fps: Option<f64>,
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) ss: Option<u32>,
    pub(crate) out: Option<std::path::PathBuf>,
    pub(crate) prefix: Option<String>,
    /// `--mp4 [PATH]`: `Some(None)` = default path, `Some(Some(p))` = at `p`.
    pub(crate) mp4: Option<Option<std::path::PathBuf>>,
    /// `--segment NAME`: render only that `[[segment]]` chapter (global frame numbering kept).
    pub(crate) segment: Option<String>,
    /// `--segments N --segment-index K`: shard the WHOLE timeline into `N` contiguous, gap-free
    /// frame ranges and render only range `K` (0-based) — so `N` machines each take one range and
    /// the frames union to exactly the full video. Distinct from `segment` (a named chapter);
    /// both may combine (the shard intersects the chapter). Global frame numbering kept.
    pub(crate) segments: Option<u32>,
    pub(crate) segment_index: Option<u32>,
    /// `--dry-run`: print the resolved plan — total frames and THIS invocation's `[start, end)`
    /// range — and exit without rendering, so a farm script can verify shards tile before
    /// committing hours of GPU.
    pub(crate) dry_run: bool,
    /// `--order`: which ORDER the frames render in ([`FrameOrder`]). Every frame still lands at its
    /// correct global index; only the order changes, so `--resume` and mp4 assembly work unchanged.
    pub(crate) order: FrameOrder,
    pub(crate) overwrite: bool,
    pub(crate) resume: bool,
    /// `--frames A..B`: render only the global frames `[A, B)` (intersected with any `--segment`
    /// chapter or shard). The render farm's unit of work — a run of contiguous frames.
    pub(crate) frames: Option<(u64, u64)>,
    /// `--norm-anchors FILE`: apply the normalize anchors in FILE instead of measuring them, so
    /// every machine rendering the tour maps the palette identically (see `anchor_file`).
    pub(crate) norm_anchors: Option<std::path::PathBuf>,
    /// `--dump-norm-anchors FILE`: measure the whole tour's anchors, write them to FILE, and stop
    /// without rendering a frame.
    pub(crate) dump_norm_anchors: Option<std::path::PathBuf>,
    /// `--farm-child`: this render is one run of a render farm — print a `frame-done` line per
    /// written frame (index, bytes, SHA-256, milliseconds) for the client process to report.
    pub(crate) farm_child: bool,
    /// `--no-reference-reuse`: every frame builds its own reference, as before 2026-10-28, instead
    /// of reusing the deepest frame's where it can ([`DeepReference`]) — to measure the difference.
    pub(crate) no_reference_reuse: bool,
}

/// The order a tour's frames render in (`--order`). The frames land at their own indices whatever
/// the order, so `--resume` and the mp4 are order-blind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FrameOrder {
    /// Frame by frame from the first (the default; dissolves need it).
    #[default]
    Sequential,
    /// `progressive`: the keyframes first, then the largest unrendered gap bisected, again and
    /// again ([`progressive_frame_order`]) — a coarse flip-book of the WHOLE tour within minutes,
    /// refining to full frame rate.
    Progressive,
    /// `deepest`: the deepest frames first, by magnification ([`deepest_frame_order`]) — the user's
    /// "render the deepest frame first and work backwards" (2026-08-18). The slowest and most
    /// failure-prone frames come first, and each frame may reuse the reference of a deeper frame
    /// already rendered ([`RefChain`]), so every dive of a tour builds one, not only the deepest.
    Deepest,
}

impl FrameOrder {
    /// `--order`'s word for each.
    pub(crate) const WORDS: [(&'static str, FrameOrder); 3] =
        [("sequential", FrameOrder::Sequential), ("progressive", FrameOrder::Progressive), ("deepest", FrameOrder::Deepest)];

    /// The order `--order WORD` names (case-insensitive), or `None`.
    pub(crate) fn parse(word: &str) -> Option<Self> {
        let w = word.to_ascii_lowercase();
        Self::WORDS.iter().find(|(n, _)| *n == w).map(|&(_, o)| o)
    }

    /// The word `--order` takes for it.
    pub(crate) fn word(self) -> &'static str {
        Self::WORDS.iter().find(|&&(_, o)| o == self).map(|&(n, _)| n).unwrap_or("sequential")
    }
}

/// The DEEPEST-FIRST render order over `[first, last]` (`--order deepest`): every frame once, by
/// decreasing depth (`depth(i)`, any monotonic measure of magnification), frames of equal depth
/// (a held shot) in time order. Within a zoom-in dive this is the dive backwards; across a tour
/// of several dives their frames interleave by depth, which [`RefChain`] is sized for. Pure, so the
/// unit test pins the permutation property `--resume` and the mp4 rest on.
pub(crate) fn deepest_frame_order(first: u64, last: u64, depth: impl Fn(u64) -> f64) -> Vec<u64> {
    let (first, last) = (first.min(last), first.max(last));
    let mut v: Vec<(f64, u64)> = (first..=last).map(|i| (depth(i), i)).collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    v.into_iter().map(|(_, i)| i).collect()
}

/// The references of the deeper frames a deepest-first render has already rendered, the most
/// recent first: what each next frame may reuse instead of building its own (`render::pick_reuse`
/// chooses, with the reuse gates: precision enough, point in the view). Zooming OUT from a frame
/// keeps its reference's point in view at more precision than the shallower frame needs, so within
/// a dive every frame after the deepest takes the one before it, extended where it asks more
/// iterations. ⛔Not in sequential order: a shallower frame's reference carried DOWN a dive is
/// picked for a wider view, so it is kept to this order, where references only ever go up.
///
/// Holds [`RefChain::KEEP`]: frames of several dives interleave by depth, and each dive keeps its
/// own line. A reference that was reused comes back extended under the same point and replaces
/// itself, so a dive holds one entry.
#[derive(Default)]
pub(crate) struct RefChain {
    refs: Vec<((FractalKind, bool, Option<(u64, u64)>), crate::render::ReuseRef)>,
}

impl RefChain {
    /// The dives a chain follows at once.
    pub(crate) const KEEP: usize = 4;

    /// The references frame `s` may take: those of its fractal, Julia state and c (as
    /// [`DeepReference::serves`]), the most recent first.
    pub(crate) fn candidates(&self, s: &Sampled) -> Vec<&crate::render::ReuseRef> {
        self.refs.iter().filter(|(k, _)| DeepReference::may_take(k, s)).map(|(_, r)| r).collect()
    }

    /// Frame `s` rendered with reference `r`: it goes first, replacing any held for the same point.
    pub(crate) fn remember(&mut self, s: &Sampled, r: crate::render::ReuseRef) {
        self.refs.retain(|(_, h)| h.point != r.point);
        self.refs.insert(0, (DeepReference::key(s), r));
        self.refs.truncate(Self::KEEP);
    }
}

/// ⭐A tour's DEEPEST FRAME'S REFERENCE, reused by every frame it can serve (the user's "render the
/// deepest frame first and work backwards", 2026-08-18; built 2026-10-28). The orbit depends only on
/// the point and the precision, so the deepest frame's — the most precise — serves every shallower
/// frame whose view still holds its point, truncated (free) or extended where a frame wants more
/// iterations (`render::try_reuse_reference` decides, with the gates the live view and the disk
/// cache use). One bignum build and cheap reuses replace a build per frame, with NO reordering: the
/// reference is simply built first, so dissolves, `--order progressive` and `--resume` see the
/// frames in their own order. The farm already shared its deepest keyframe's this way (`--prebuild`).
///
/// Only frames of the same fractal, Julia state and c take it (`key`): a reference is the orbit of
/// one formula. A dual view, an L-system or a custom formula takes none.
pub(crate) struct DeepReference {
    pub(crate) reuse: crate::render::ReuseRef,
    key: (FractalKind, bool, Option<(u64, u64)>),
}

impl DeepReference {
    /// What a reference depends on besides its point: the fractal, the Julia flag and c (as bits,
    /// so equal means identical).
    fn key(s: &Sampled) -> (FractalKind, bool, Option<(u64, u64)>) {
        (s.fractal, s.julia && s.fractal.supports_julia(), s.julia_c.map(|(a, b)| (a.to_bits(), b.to_bits())))
    }

    /// Whether the frame sampled as `s` may take it.
    pub(crate) fn serves(&self, s: &Sampled) -> bool {
        Self::may_take(&self.key, s)
    }

    /// Whether a frame sampled as `s` may take a reference built for `key`: a single view of an
    /// escape-time fractal, no custom formula, no masses (a reference with them is their orbit, built
    /// fresh at its frame's center: design/masses.md §15), the same fractal, Julia flag and c.
    pub(crate) fn may_take(key: &(FractalKind, bool, Option<(u64, u64)>), s: &Sampled) -> bool {
        !s.dual
            && s.custom.is_none()
            && s.masses.is_none()
            && s.fractal.is_escape_time()
            && Self::key(s) == *key
    }
}

#[cfg(test)]
#[path = "../tests/unit/scripting/deep_reference_tests.rs"]
mod deep_reference_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/deepest_order_tests.rs"]
mod deepest_order_tests;

/// The half-open frame range `[start, end)` of shard `k` of `n` over `frames` total frames:
/// `[⌊k·F/N⌋, ⌊(k+1)·F/N⌋)`. This exact formula is what guarantees the shards TILE: consecutive
/// shards share a boundary (this shard's `end` is the next one's `start`), their union is
/// `[0, F)` with no overlap, and the `F mod N` remainder frames spread one-each across the low
/// shards — no off-by-one, no double-render, no gap (the multi-machine correctness the feature
/// exists for). Pure, so the unit test below can pin the tiling property outright.
/// The PROGRESSIVE (preview-first) render order over `[first, last]`: the seed frames — the
/// endpoints plus every keyframe arrival snapped to a frame index — in time order, then the
/// midpoint of the largest gap between already-scheduled frames, repeated until every frame is
/// scheduled. A temporal bisection: within seconds the whole tour exists as a coarse flip-book
/// (one frame per keyframe), then ½, then ¼ and ¾ of each interval, … down to full rate — so a
/// mis-framed deep keyframe or a palette drift is visible before hours of GPU are committed.
/// Ties break toward the EARLIER gap, so the refinement sweeps left-to-right at each level and
/// the schedule is deterministic. Emits every frame in `[first, last]` exactly once (the unit
/// test pins the permutation property, which is what `--resume`/mp4 correctness rests on).
pub(crate) fn progressive_frame_order(first: u64, last: u64, keyframes: &[u64]) -> Vec<u64> {
    use std::cmp::Reverse;
    let (first, last) = (first.min(last), first.max(last));
    let mut seeds: std::collections::BTreeSet<u64> =
        keyframes.iter().copied().filter(|f| (first..=last).contains(f)).collect();
    seeds.insert(first);
    seeds.insert(last);
    let seeds: Vec<u64> = seeds.into_iter().collect();
    let mut out: Vec<u64> = seeds.clone();
    // Max-heap of gaps (length, Reverse(start)): between consecutive scheduled frames `a` and
    // `b`, a gap of length `b − a ≥ 2` still holds unscheduled frames strictly between them.
    fn push_gap(heap: &mut std::collections::BinaryHeap<(u64, Reverse<u64>)>, a: u64, b: u64) {
        if b - a >= 2 {
            heap.push((b - a, Reverse(a)));
        }
    }
    let mut heap = std::collections::BinaryHeap::new();
    for w in seeds.windows(2) {
        push_gap(&mut heap, w[0], w[1]);
    }
    while let Some((len, Reverse(a))) = heap.pop() {
        let b = a + len;
        let m = a + len / 2;
        out.push(m);
        push_gap(&mut heap, a, m);
        push_gap(&mut heap, m, b);
    }
    out
}

#[cfg(test)]
#[path = "../tests/unit/scripting/resume_vetting_tests.rs"]
mod resume_vetting_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/order_tests.rs"]
mod order_tests;

/// The normalize range for tour time `t`, interpolated piecewise-linearly between the
/// canonical keyframe anchors `(t, (lo, hi))` (time-sorted). Clamped at both ends;
/// `None` when no anchor measured. Pure, so the mapping for a frame is a function of the
/// TOUR alone — not of render order, of what a `--resume` skipped, or of which shard the
/// frame landed on.
pub(crate) fn norm_anchor_range(anchors: &[(f64, (f32, f32))], t: f64) -> Option<(f32, f32)> {
    let (first, rest) = anchors.split_first()?;
    if t <= first.0 {
        return Some(first.1);
    }
    let mut prev = first;
    for a in rest {
        if t <= a.0 {
            let w = ((t - prev.0) / (a.0 - prev.0).max(f64::EPSILON)).clamp(0.0, 1.0) as f32;
            return Some((
                prev.1 .0 + (a.1 .0 - prev.1 .0) * w,
                prev.1 .1 + (a.1 .1 - prev.1 .1) * w,
            ));
        }
        prev = a;
    }
    Some(prev.1)
}

/// Equalize colors' distribution for tour time `t` (coloring plan C6b): blended between the
/// keyframe anchors `(t, distribution)` (time-sorted) share by share, at exactly
/// [`norm_anchor_range`]'s weights, and clamped at both ends the same; `None` when none was
/// measured. Pure, so how a frame is equalized is a function of the TOUR alone, as its range is:
/// the same in any render order, across `--resume` and across shards, and it moves smoothly from
/// one keyframe's to the next's instead of flickering as a frame-by-frame measurement would.
pub(crate) fn norm_anchor_eq(
    anchors: &[(f64, fractadyne_core::coloring::Quantiles)],
    t: f64,
) -> Option<fractadyne_core::coloring::Quantiles> {
    let (first, rest) = anchors.split_first()?;
    if t <= first.0 {
        return Some(first.1);
    }
    let mut prev = first;
    for a in rest {
        if t <= a.0 {
            let w = ((t - prev.0) / (a.0 - prev.0).max(f64::EPSILON)).clamp(0.0, 1.0) as f32;
            return Some(fractadyne_core::coloring::quantiles_zip(&prev.1, &a.1, |p, q| p + (q - p) * w));
        }
        prev = a;
    }
    Some(prev.1)
}

#[cfg(test)]
#[path = "../tests/unit/scripting/norm_anchor_tests.rs"]
mod norm_anchor_tests;

/// The normalize-anchor file (`--dump-norm-anchors` / `--norm-anchors`).
pub(crate) mod anchor_file;

/// The frame indices a tour's normalize anchors are measured at: every keyframe's arrival snapped
/// to a frame, clamped to the TOUR's last frame, deduplicated.
///
/// ⚠The clamp is to the tour, never to the part of it being rendered. It used to be the range's
/// own last frame, so a `--segments` shard or `--segment` chapter ending between two keyframes
/// measured its last anchor at its OWN last frame instead of at the next keyframe — a different
/// view, a different range, and a palette mapping that disagreed with the full render's on every
/// frame of the shard after the previous keyframe (the "identical across shards" promise broken
/// by the shard's own end).
pub(crate) fn anchor_keyframe_frames(arrivals: impl Iterator<Item = f64>, fps: f64, frames: u64) -> Vec<u64> {
    let last = frames.saturating_sub(1);
    let mut v: Vec<u64> = arrivals.map(|at| ((at * fps).round() as u64).min(last)).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Measure only the anchors the frames `first..=last` can use — and get exactly the mapping the
/// whole tour's anchors give them.
///
/// [`norm_anchor_range`] interpolates between the two MEASURED anchors that bracket a frame's time
/// and clamps beyond the ends; a keyframe whose view is all interior measures nothing (`None`). So
/// a range needs every keyframe inside it, plus the nearest keyframe on each side that measured
/// something — together a contiguous run of the full anchor list, which brackets every time in the
/// range just as the full list does. For the whole tour this measures every keyframe, in order,
/// exactly as before; for a shard it skips the keyframes that cannot affect it, each of which costs
/// a reference build at its depth.
pub(crate) fn anchors_for_range<A>(
    kf_frames: &[u64],
    first: u64,
    last: u64,
    measure: &mut dyn FnMut(u64) -> Option<A>,
) -> Vec<A> {
    let lo = kf_frames.partition_point(|&k| k < first);
    let hi = kf_frames.partition_point(|&k| k <= last).max(lo);
    let mut out = Vec::new();
    if let Some(a) = kf_frames[..lo].iter().rev().find_map(|&k| measure(k)) {
        out.push(a);
    }
    out.extend(kf_frames[lo..hi].iter().filter_map(|&k| measure(k)));
    if let Some(a) = kf_frames[hi..].iter().find_map(|&k| measure(k)) {
        out.push(a);
    }
    out
}

/// `--frames A..B` — frames `A` through `B−1`, Rust's half-open range notation, which is how the
/// render farm hands out runs — or `A..=B`, inclusive of `B`. Returns the half-open `[start, end)`.
/// An empty or reversed range is an error, never "render nothing" or "render everything": a farm
/// run that silently rendered a different set of frames is the costliest way to get this wrong.
pub(crate) fn parse_frame_range(s: &str) -> Result<(u64, u64), String> {
    let t = s.trim();
    let (a, b, inclusive) = if let Some((a, b)) = t.split_once("..=") {
        (a, b, true)
    } else if let Some((a, b)) = t.split_once("..") {
        (a, b, false)
    } else {
        return Err(format!("--frames \"{s}\": expected START..END (END not rendered) or START..=END"));
    };
    let num = |v: &str| {
        v.trim()
            .parse::<u64>()
            .map_err(|_| format!("--frames \"{s}\": \"{}\" is not a frame number", v.trim()))
    };
    let (a, b) = (num(a)?, num(b)?);
    let end = if inclusive {
        b.checked_add(1).ok_or_else(|| format!("--frames \"{s}\": end is out of range"))?
    } else {
        b
    };
    if end <= a {
        return Err(format!("--frames \"{s}\": selects no frames (the end must come after the start)"));
    }
    Ok((a, end))
}

#[cfg(test)]
#[path = "../tests/unit/scripting/frame_range_tests.rs"]
mod frame_range_tests;

pub(crate) fn segment_range(frames: u64, n: u64, k: u64) -> (u64, u64) {
    let n = n.max(1);
    let k = k.min(n - 1);
    (k * frames / n, (k + 1) * frames / n)
}

#[cfg(test)]
#[path = "../tests/unit/scripting/segment_props.rs"]
mod segment_props;

/// Everything the tour renderer needs, after merging the CLI over the script's `[render]` block.
pub(crate) struct ResolvedTourRender {
    pub(crate) fps: f64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) ss: u32,
    pub(crate) out: std::path::PathBuf,
    pub(crate) prefix: String,
    pub(crate) mp4: Option<std::path::PathBuf>,
}

/// A tour's frame count at `fps` — the SAME formula on every machine, which is what sharding and
/// the render farm depend on (every host must agree on F for frame ranges to mean one thing).
pub(crate) fn tour_frame_count(total: f64, fps: f64) -> u64 {
    if total <= 0.0 {
        1
    } else {
        (total * fps).round() as u64 + 1
    }
}

impl TourRenderConfig {
    /// Merge: CLI flag > script `[render]` > built-in default.
    pub(crate) fn resolve(&self, script: &TourRender, script_path: &std::path::Path) -> ResolvedTourRender {
        let width = self.width.or(script.width).unwrap_or(1280).clamp(16, 16384);
        let height = self
            .height
            .or(script.height)
            .unwrap_or((width * 9 / 16).max(16))
            .clamp(16, 16384);
        let out = self
            .out
            .clone()
            .or_else(|| script.out.clone())
            .unwrap_or_else(|| std::path::PathBuf::from("frames"));
        let prefix = self
            .prefix
            .clone()
            .or_else(|| script.prefix.clone())
            .unwrap_or_else(|| {
                script_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "frame".to_string())
            });
        ResolvedTourRender {
            // Sub-1 fps is legitimate: sampling a long dive at --fps 0.25 is how the deep
            // regression holds get inspected without rendering thousands of frames.
            fps: self.fps.or(script.fps).unwrap_or(30.0).max(1.0e-3),
            width,
            height,
            ss: self.ss.or(script.ss).unwrap_or(1).clamp(1, 8),
            mp4: self
                .mp4
                .clone()
                .or_else(|| script.mp4.clone())
                .map(|p| p.unwrap_or_else(|| out.join(format!("{prefix}.mp4")))),
            out,
            prefix,
        }
    }
}

/// The viewer's own settings, saved when a tour starts so the script's iteration budget and
/// coloring don't outlive it.
pub(crate) struct PlaybackRestore {
    pub(crate) max_iter: u32,
    pub(crate) auto_iter: bool,
    /// The viewer's whole coloring (coloring plan B4): the palette a keyframe chooses, the gradient
    /// a palette morph installs (which clears the viewer's segments: `apply_script_palette`) and
    /// `[render.coloring]` all go back with it.
    pub(crate) coloring: fractadyne_state::ColoringSpec,
    /// Overlay toggles a script may drive (`minimap`, `orbits` keyframe fields) — the viewer's
    /// own settings, handed back when the tour ends like the budget and palette above.
    pub(crate) minimap: bool,
    pub(crate) show_orbits: bool,
    /// The viewer's own dual-view divider position, handed back when the tour ends — a script that
    /// widens the Julia panel is doing it for the presentation, not editing the session.
    pub(crate) dual_split: f32,
}

/// A resolved chapter: `[start, end)` in tour seconds.
pub(crate) struct Segment {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) start: f64,
    pub(crate) end: f64,
}

/// A resolved keyframe: parsed center, the time the glide *reaches* it, how long it holds there,
/// and the easing of the glide arriving at it.
/// How a keyframe's picture arrives. See `KeyframeFile::transition`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum TransitionKind {
    #[default]
    Cut,
    /// Rise from black.
    Fade,
    /// The previous picture stays frozen while this one rises through it.
    Dissolve,
}

impl TransitionKind {
    fn parse(s: Option<&str>) -> TransitionKind {
        match s.map(|x| x.trim().to_ascii_lowercase()).as_deref() {
            Some("fade") => TransitionKind::Fade,
            Some("dissolve") | Some("crossfade") => TransitionKind::Dissolve,
            _ => TransitionKind::Cut,
        }
    }
}

/// What the renderer must do to a finished frame to realize a transition.
///
/// Deliberately a description of a PIXEL operation rather than of camera state: transitions are
/// composited after the frame exists, so they cost nothing in the renderer and cannot perturb the
/// iteration budget, the reference, or anything else the frame-cost controller measures.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Composite {
    /// Multiply the frame toward black (0 = black, 1 = untouched).
    Scale(f32),
    /// Mix the frozen pre-transition frame with this one: `frozen*(1-a) + this*a`.
    Blend(f32),
}

struct Kf {
    /// The script's `id` (or `#index`) — what harnesses and error messages call this keyframe.
    id: String,
    at: f64,
    hold: f64,
    transition: TransitionKind,
    transition_secs: f64,
    fade_out_secs: f64,
    ease: EaseKind,
    cx: fractadyne_core::BigFloat,
    cy: fractadyne_core::BigFloat,
    logmag: f64,
    fractal: FractalKind,
    /// The custom formula in force here (`fractal` is `Custom` while it is shown), inherited forward.
    custom: Option<std::sync::Arc<crate::custom_formula::CustomFormula>>,
    julia: bool,
    // Discrete (non-interpolated) state, inherited forward.
    dual: bool,
    /// Dual-view split fraction (left panel), inherited forward and INTERPOLATED along a glide —
    /// `None` until a keyframe states one, which leaves the viewer's own divider alone.
    dual_split: Option<f32>,
    julia_c: Option<(f64, f64)>,
    orbits: bool,
    minimap: bool,
    /// The masses' markers show (format 9): stepped, as the overlays are.
    mass_markers: bool,
    /// The distortion grid's strength (format 9; 0: none), interpolated along a glide.
    mass_grid: f64,
    orbit: Option<(f64, f64)>,
    /// How the orbit is drawn, and how many (format 10): its steps and its last point interpolated
    /// along a glide, the rest stepped.
    orbit_look: OrbitLook,
    /// Exact iteration budget at this keyframe (interpolated geometrically along a glide), or
    /// `None` to leave the budget to `[render]` / the session.
    max_iter: Option<u32>,
    /// Index into `Playback::palettes` for this keyframe's coloring (interpolated along a glide).
    palette: Option<usize>,
    /// The L-system state (angle and draw-on interpolated along a glide).
    ls: LsTour,
    /// The wave traps' phases (interpolated along a glide).
    phases: TrapPhases,
    /// The view's rotation, degrees, unwrapped (interpolated along a glide; 0 until stated).
    rotate: f64,
    /// The palette's offset, palette cycles, unwrapped (interpolated along a glide; `None` until
    /// stated: the coloring's own).
    palette_offset: Option<f64>,
    /// The coloring keys the keyframes have named up to here, each its latest value (format 6;
    /// `None` until one does): stepped at the keyframe, not glided.
    coloring: Option<std::sync::Arc<Vec<(String, String)>>>,
    /// The masses here (format 7; `None` until a keyframe places some), glided where the next
    /// keyframe's can be ([`masses_between`]).
    masses: Option<fractadyne_core::masses::Masses>,
    /// The dual view's Julia pane framed here (format 12; `None` until a keyframe frames it), glided.
    julia_view: Option<JuliaView>,
    /// The masses' trails here and how they look (format 12; `None`: none), the fade and width glided.
    mass_trails: Option<crate::mass_motion::TrailLook>,
}

/// The dual view's Julia pane as a keyframe frames it (format 12): its center, its magnification
/// (natural log, as the camera's `logmag`) and its rotation in degrees, unwrapped.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct JuliaView {
    pub(crate) cx: fractadyne_core::BigFloat,
    pub(crate) cy: fractadyne_core::BigFloat,
    pub(crate) logmag: f64,
    pub(crate) rotate: f64,
}

impl JuliaView {
    /// The framing `ease` of the way to `b`: the zoom in log space and the turn unwrapped, as the
    /// camera's glide; the center at the depth's precision, and exactly itself where it does not move
    /// (a rounded center is another point: see [`Playback::sample`]).
    pub(crate) fn toward(&self, b: &JuliaView, ease: f64) -> JuliaView {
        let logmag = self.logmag + (b.logmag - self.logmag) * ease;
        let (cx, cy) = if self.cx == b.cx && self.cy == b.cy {
            (self.cx.clone(), self.cy.clone())
        } else {
            let octaves = (logmag / std::f64::consts::LN_2).max(0.0).ceil() as u64;
            let p = fractadyne_core::precision_for_octaves(octaves);
            (
                fractadyne_core::lerp_bf(&self.cx, &b.cx, ease, p),
                fractadyne_core::lerp_bf(&self.cy, &b.cy, ease, p),
            )
        };
        JuliaView {
            cx,
            cy,
            logmag,
            rotate: self.rotate + (b.rotate - self.rotate) * ease,
        }
    }

    /// Frame `vp`, the Julia pane at its own size, this way.
    pub(crate) fn frame(&self, vp: &mut fractadyne_core::Viewport) {
        vp.rotation = fractadyne_core::wrap_rotation(self.rotate);
        vp.set_center_log2mag(
            self.cx.clone(),
            self.cy.clone(),
            self.logmag / std::f64::consts::LN_2,
        );
    }
}

/// The fully-resolved tour state at a moment in time: interpolated camera + the active keyframe's
/// discrete overlays (dual view, Julia pin, orbits).
/// One tick of the playback clock (see [`FractadyneApp::advance_playback_core`]).
pub(crate) enum PlaybackTick {
    /// No playback active.
    Idle,
    /// Still playing (the viewport was advanced).
    Playing,
    /// The tour just ended: `Some(name)` = surface a "finished" toast; `None` = a benchmark run
    /// whose report dialog was already queued.
    Finished(Option<String>),
    /// A finished tour, still loaded so its player stays on screen. The camera was re-sampled (a
    /// scrub while stopped must move the view) but the clock did not advance, so this must NOT
    /// drive a repaint — otherwise a finished tour spins the render loop forever.
    Ended,
}

/// Read + parse a tour script, rejecting a retired v1 file with a migration message and warning
/// (on stderr) about a version from a newer build. Shared by every entry point so the diagnosis
/// is identical whether the script came from the CLI, the file dialog, or a test harness.
fn read_script(path: &std::path::Path) -> Result<ScriptFile, String> {
    crumb_reading_script(path);
    let text = std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    parse_script_text(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The breadcrumb for reading a tour script, so a watchdog warning while one is read and its
/// formulas compiled names that, not the phase before it. The file name only: no folder in the log.
fn crumb_reading_script(path: &std::path::Path) {
    let name = path.file_name().map_or_else(|| "?".into(), |n| n.to_string_lossy());
    crate::diag::breadcrumb(format!("tour: reading the script {name}"));
}

/// Parse script TOML from memory — the path-free half of [`read_script`], so the selftest can
/// resolve the shipped tours (compiled in with `include_str!`) without touching the filesystem.
fn parse_script_text(text: &str) -> Result<ScriptFile, String> {
    check_format_version(text)?;
    toml::from_str(text).map_err(|e| format!("parse: {e}"))
}

/// Resolve script TOML from memory into a playable tour. Used by the selftest suite.
pub(crate) fn parse_tour_text(text: &str) -> Result<Playback, String> {
    resolve_script(parse_script_text(text)?, None)
}

/// Gate a script on its `format_version` **before** deserializing, so a v1 file gets a migration
/// message instead of playing as garbage. v1 and v2 share no timing keys: v1's `secs`/`mag` simply
/// don't exist in v2, so serde would default every keyframe to t=0 at 1× and the tour would render
/// as one still frame of the whole set. There is deliberately no v1 reader — the format changed
/// while the app had no users, and carrying a dead branch costs more than the migration did.
fn check_format_version(text: &str) -> Result<(), String> {
    let doc: toml::Value = toml::from_str(text).map_err(|e| format!("parse script: {e}"))?;
    let ver = doc.get("format_version").and_then(|v| v.as_integer()).unwrap_or(0);
    if ver < SCRIPT_FORMAT_MIN as i64 {
        return Err(format!(
            "this script is format v{ver}, which this build no longer reads (current: v{}).\n\
             v2 changed the timeline to ABSOLUTE keyframe times and reorganized the file:\n  \
             [[keyframe]] secs = N        -> t = <absolute arrival second>\n  \
             mag = N / mag_log10 = N      -> zoom = N  or  zoom = \"6.5e94\"\n  \
             center_re / center_im        -> re / im   (or location = \"id\")\n  \
             [[caption]]/[[callout]]/[[spotlight]] -> [[annotation]] with kind = \"...\", at -> t\n  \
             top-level render settings    -> a [render] block\n\
             See TOURS.md for the full schema and tours/ for migrated examples.",
            SCRIPT_FORMAT_VERSION
        ));
    }
    if ver > SCRIPT_FORMAT_VERSION as i64 {
        eprintln!(
            "Warning: script format v{ver} is newer than this build (v{}); newer features may \
             not apply.",
            SCRIPT_FORMAT_VERSION
        );
    }
    Ok(())
}

/// Load + resolve a tour script file into a ready [`Playback`] (no palette side effects, no
/// dialogs) — shared by the `--divetest` harness; `load_script` remains the interactive path.
pub(crate) fn parse_tour_file(path: &std::path::Path) -> Result<Playback, String> {
    let mut pb = resolve_script(read_script(path)?, None)?;
    pb.source = Some(path.to_path_buf());
    Ok(pb)
}

/// A tour palette: either a built-in preset (applied verbatim, so a static tour colors exactly as
/// selecting that preset would) or explicit gradient stops.
#[derive(Clone)]
pub(crate) enum TourPalette {
    Preset(usize),
    Stops(Vec<[f32; 4]>),
}

/// What the app should do with the coloring for the current frame (see `Sampled::palette`).
pub(crate) enum PaletteApply {
    /// Select a built-in preset.
    Preset(usize),
    /// Install these gradient stops (`[pos, r, g, b]`, linear RGB) as the custom palette —
    /// a keyframe-to-keyframe palette morph resolves to this.
    Stops(Vec<[f32; 4]>),
}

impl TourPalette {
    /// Gradient stops as `[pos, r, g, b]`, whatever the source.
    fn stops(&self) -> Vec<[f32; 4]> {
        match self {
            TourPalette::Stops(s) => s.clone(),
            TourPalette::Preset(i) => fractadyne_color::PRESETS[*i]
                .stops
                .iter()
                .map(|(p, c)| [*p, c[0], c[1], c[2]])
                .collect(),
        }
    }

    /// Linear-RGB color at gradient position `u` (0..1), interpolating between stops.
    fn color_at(stops: &[[f32; 4]], u: f32) -> [f32; 3] {
        if stops.is_empty() {
            return [0.0; 3];
        }
        let first = stops[0];
        let last = stops[stops.len() - 1];
        if u <= first[0] {
            return [first[1], first[2], first[3]];
        }
        for w in stops.windows(2) {
            let (a, b) = (w[0], w[1]);
            if u <= b[0] {
                let span = (b[0] - a[0]).max(1.0e-6);
                let f = ((u - a[0]) / span).clamp(0.0, 1.0);
                return [
                    a[1] + (b[1] - a[1]) * f,
                    a[2] + (b[2] - a[2]) * f,
                    a[3] + (b[3] - a[3]) * f,
                ];
            }
        }
        [last[1], last[2], last[3]]
    }

    /// Cross-fade two palettes at `t` (0..1). Their stop *positions* generally differ, so both are
    /// resampled onto the same evenly spaced grid and the colors blended there — the only way to
    /// morph gradients whose shapes don't line up.
    fn blend(a: &TourPalette, b: &TourPalette, t: f32) -> Vec<[f32; 4]> {
        let (sa, sb) = (a.stops(), b.stops());
        let n = fractadyne_color::MAX_STOPS;
        (0..n)
            .map(|i| {
                let pos = i as f32 / (n - 1) as f32;
                let ca = Self::color_at(&sa, pos);
                let cb = Self::color_at(&sb, pos);
                [
                    pos,
                    ca[0] + (cb[0] - ca[0]) * t,
                    ca[1] + (cb[1] - ca[1]) * t,
                    ca[2] + (cb[2] - ca[2]) * t,
                ]
            })
            .collect()
    }
}

pub(crate) struct Sampled {
    pub(crate) cx: fractadyne_core::BigFloat,
    pub(crate) cy: fractadyne_core::BigFloat,
    pub(crate) logmag: f64,
    pub(crate) fractal: FractalKind,
    /// The custom formula this frame shows when `fractal` is `Custom`.
    pub(crate) custom: Option<std::sync::Arc<crate::custom_formula::CustomFormula>>,
    /// Its values glide in this tour ([`Playback::values_glide`]).
    pub(crate) values_glide: bool,
    pub(crate) julia: bool,
    pub(crate) dual: bool,
    /// Dual-view split (left-panel fraction) when the script states one; `None` = leave the
    /// viewer's divider where it is.
    pub(crate) dual_split: Option<f32>,
    pub(crate) julia_c: Option<(f64, f64)>,
    pub(crate) orbits: bool,
    pub(crate) minimap: bool,
    /// A marker shows where each mass is this frame.
    pub(crate) mass_markers: bool,
    /// The distortion grid's strength this frame (0: none).
    pub(crate) mass_grid: f64,
    pub(crate) orbit: Option<(f64, f64)>,
    /// How that orbit is drawn this frame, and how many beside it.
    pub(crate) orbit_look: OrbitLook,
    /// Exact iteration budget this frame wants, when the script states one.
    pub(crate) max_iter: Option<u32>,
    /// Coloring for this frame, when the script states one.
    pub(crate) palette: Option<PaletteApply>,
    /// The L-system state this frame shows (when `fractal` is an L-system).
    pub(crate) ls: LsTour,
    /// The wave traps' phases this frame, where the script states them.
    pub(crate) phases: TrapPhases,
    /// The view's rotation this frame, degrees, unwrapped (0: unturned); a viewport takes it
    /// wrapped ([`Sampled::turn`]).
    pub(crate) rotate: f64,
    /// The palette's offset this frame, palette cycles, unwrapped, where the script states one; the
    /// coloring takes it wrapped ([`palette_offset_wrapped`]).
    pub(crate) palette_offset: Option<f64>,
    /// The coloring keys the keyframes have named up to this frame's (format 6), when any has.
    pub(crate) coloring: Option<std::sync::Arc<Vec<(String, String)>>>,
    /// The masses this frame (format 7; `None`: none), glided between keyframes where they can be.
    pub(crate) masses: Option<fractadyne_core::masses::Masses>,
    /// The Julia pane's framing this frame, where the script states one (format 12).
    pub(crate) julia_view: Option<JuliaView>,
    /// The masses' trails this frame and how they look (format 12; `None`: none).
    pub(crate) mass_trails: Option<crate::mass_motion::TrailLook>,
}

impl Sampled {
    /// Turn `vp` as this frame is turned (design/view-rotation.md): the angle wrapped, in f64, so
    /// a glide of many turns keeps its fraction. A tour that never states `rotate` leaves it 0.
    pub(crate) fn turn(&self, vp: &mut fractadyne_core::Viewport) {
        vp.rotation = fractadyne_core::wrap_rotation(self.rotate);
    }
}

/// Aggregates sampled while a benchmark tour plays.
pub(crate) struct Bench {
    frames: u64,
    sum_frame_ms: f64,
    sum_cpu_ms: f64,
    min_fps: f64,
    max_fps: f64,
    peak_ram: u64,
    sum_ram: u64,
    warmup_left: u32,
}

impl Bench {
    fn new() -> Self {
        Bench {
            frames: 0,
            sum_frame_ms: 0.0,
            sum_cpu_ms: 0.0,
            min_fps: f64::INFINITY,
            max_fps: 0.0,
            peak_ram: 0,
            sum_ram: 0,
            warmup_left: 12,
        }
    }
}

/// An active camera tour (and optional benchmark sampling).
pub(crate) struct Playback {
    pub(crate) name: String,
    /// The file this tour was loaded from, when there was one. The render dialog needs it (it
    /// renders the SCRIPT, not the live state), and the built-in benchmark has none — which is
    /// exactly why it is an Option rather than a path everyone assumes exists.
    pub(crate) source: Option<std::path::PathBuf>,
    kfs: Vec<Kf>,
    /// A custom formula's values glide from keyframe to keyframe (format 4 on), or step (before).
    values_glide: bool,
    pub(crate) total: f64,
    /// Repeat when the end is reached (`loop` in the script; toggled by the status-bar transport).
    pub(crate) loop_: bool,
    /// Has the tour been ticked yet? (Was `t0`, the wall-clock origin. The clock is now an
    /// ACCUMULATOR — `cur_t += dt * speed` — because a derived `now - t0` cannot express pause,
    /// seek or speed: every transport control would have to fake them by moving the origin, and
    /// the pacer already moves the origin for its own reasons.)
    pub(crate) started: bool,
    pub(crate) bench: Option<Bench>,
    /// Timed narration overlays (drawn by the app over the fractal + into exported frames).
    pub(crate) captions: Vec<Caption>,
    /// Coordinate-anchored labeled markers (drawn over the fractal + into exported frames).
    pub(crate) callouts: Vec<Callout>,
    /// Spotlight vignettes (dim outside a soft circle; applied in the color shader).
    pub(crate) spotlights: Vec<Spotlight>,
    /// Palettes the keyframes reference (by index).
    palettes: Vec<TourPalette>,
    /// Chapters, in time order (may be empty).
    pub(crate) segments: Vec<Segment>,
    /// What the script's `[render]` block asked for (CLI flags override — see `TourRenderConfig`).
    pub(crate) render: TourRender,
    /// How the live clock treats a renderer that can't keep up (`[playback] pace`).
    pub(crate) pace: Pace,
    /// Seconds a `Settled` hold may wait for the view to resolve before moving on.
    settle_timeout: f64,
    /// Wall-clock seconds the current hold has already spent waiting, and which keyframe it is
    /// waiting at (so the budget resets at the next hold rather than accumulating across the tour).
    settle_waited: f64,
    settle_kf: usize,
    /// Wall-clock seconds the PACER has held the clock effectively stopped, for any reason. The
    /// settled-hold branch below has always been bounded by `settle_timeout`; the lag-based
    /// dilation was not bounded by anything, and a tour that reaches a view whose reference can
    /// never install (the freeze guard refuses it) sits at `hold = 1.0` forever — reported from
    /// the field as a hang at 3:35 of the grand tour, with the renderer still working and the
    /// clock simply never advancing again. A tour must always finish.
    pace_waited: f64,
    /// Latched once `pace_waited` exceeds the timeout: the pacer has given up waiting and lets the
    /// clock run until the pipeline actually catches up (`hold` falls on its own).
    pace_released: bool,
    /// Wall-clock seconds the clock has been held at the CURRENT hold waiting on that hold's own
    /// in-flight prefetched reference (see the pacing block) — its independent bound, so a wedged
    /// build can't hold a tour hostage past 6× `settle_timeout`.
    hold_ref_waited: f64,
    /// Current tour time (seconds) — the authoritative clock, advanced by `advance_playback_core`.
    pub(crate) cur_t: f64,
    /// Transport: playback rate multiplier, and whether the clock is user-paused. Distinct from
    /// `paced_hold`, which is the RENDERER asking for time; these two are the USER asking.
    pub(crate) speed: f64,
    pub(crate) paused: bool,
    /// The tour has reached its end and stopped there. The player STAYS on screen in this state —
    /// a finished tour is the one moment you most want to scrub back into it, and the old
    /// behavior (tear the transport down the instant the clock ran out) took that away. The
    /// script's own iteration budget and coloring are still applied; the viewer's are handed back
    /// only when the player is closed (`stop_playback`). Scrubbing or pressing play clears it.
    pub(crate) finished: bool,
    /// How much the pacer is holding the tour clock back this frame: 0 = playing in real time,
    /// 1 = fully stopped (waiting for the renderer). The status bar reads this so a stalled
    /// progress percentage says WHY instead of looking like a hang — which is exactly how it was
    /// first reported ("the script stopped").
    pub(crate) paced_hold: f64,
    /// Wall-clock of the previous `advance_playback` frame — gives the per-frame `dt` the
    /// pipeline pacer needs to dilate the tour clock (see `advance_playback`). `None` = first frame.
    pub(crate) last_now: Option<f64>,
    /// Where a WALL-CLOCK-locked playback would be — advanced by `dt * speed` with NO pacer
    /// dilation, so `wall_t - cur_t` is exactly the time the pacer/settle-holds have stolen. Drives
    /// the transport's "ghost" scrub tick (the tour clock has drifted behind real time). Reset to
    /// `cur_t` on any seek/restart, so drift is always measured from the last thing the USER did.
    pub(crate) wall_t: f64,
}

impl Playback {
    /// Sample the eased camera state at time `e` (seconds, expected in `[0, total]`):
    /// the segment-interpolated center, `ln(magnification)`, fractal, and Julia flag.
    /// Shared by live playback and the headless tour renderer.
    /// What compositing (if any) a frame at time `e` needs. `None` means "leave the frame alone",
    /// which is the answer for the overwhelming majority of frames in any tour.
    ///
    /// Fade-out is checked BEFORE fade-in: when a keyframe both rises from black and sinks back into
    /// it, and its hold is short enough that the two windows overlap, sinking must win — otherwise
    /// the tour's final frame brightens instead of going dark, which is the one moment a viewer is
    /// guaranteed to be looking at.
    pub(crate) fn transition_at(&self, e: f64) -> Option<Composite> {
        let k = self.kfs.iter().rev().find(|k| k.at <= e + 1e-9)?;
        let since = e - k.at;
        // Sink to black over the last `fade_out_secs` of this keyframe's hold.
        if k.fade_out_secs > 0.0 {
            let start = k.hold - k.fade_out_secs;
            if since >= start - 1e-9 && since <= k.hold + 1e-9 {
                let a = ((k.hold - since) / k.fade_out_secs).clamp(0.0, 1.0);
                return Some(Composite::Scale(a as f32));
            }
        }
        if k.transition_secs <= 0.0 || since > k.transition_secs {
            return None;
        }
        let a = (since / k.transition_secs).clamp(0.0, 1.0) as f32;
        match k.transition {
            TransitionKind::Cut => None,
            TransitionKind::Fade => Some(Composite::Scale(a)),
            TransitionKind::Dissolve => Some(Composite::Blend(a)),
        }
    }

    /// The deepest keyframe: its frame at `fps` (within the tour's `frames`) and its zoom as log10.
    pub(crate) fn deepest_keyframe(&self, fps: f64, frames: u64) -> Option<(u64, f64)> {
        let k = self.kfs.iter().max_by(|a, b| a.logmag.total_cmp(&b.logmag))?;
        Some((((k.at * fps).round() as u64).min(frames.saturating_sub(1)), k.logmag / std::f64::consts::LN_10))
    }

    /// What a render farm must know of a tour rendered at `fps` in `frames` frames (design §5): the
    /// frames a run may not START at — mid-dissolve frames, which blend with the frame before them
    /// in the same process — and the held shots `[first, end)`, where the camera is still and a
    /// GPU of another class would show as a jump. Frame times as the renderer computes them.
    pub(crate) fn farm_layout(&self, fps: f64, frames: u64) -> (Vec<bool>, Vec<(u64, u64)>) {
        let t_of = |i: u64| if self.total <= 0.0 { 0.0 } else { (i as f64 / fps).min(self.total) };
        let blend = (0..frames).map(|i| matches!(self.transition_at(t_of(i)), Some(Composite::Blend(_)))).collect();
        let holds = self
            .kfs
            .iter()
            .filter(|k| k.hold > 0.0)
            .map(|k| (((k.at * fps).ceil() as u64).min(frames), ((((k.at + k.hold) * fps).floor() as u64) + 1).min(frames)))
            .filter(|&(a, e)| e > a + 1)
            .collect();
        (blend, holds)
    }

    /// Does any keyframe ask for a dissolve? The renderer needs to know up front, because a
    /// dissolve blends against the frame that preceded it and so requires SEQUENTIAL render order.
    pub(crate) fn has_dissolve(&self) -> bool {
        self.kfs
            .iter()
            .any(|k| k.transition == TransitionKind::Dissolve && k.transition_secs > 0.0)
    }

    /// The camera's depth at time `e` (natural log of the magnification) exactly as [`Self::sample`]
    /// computes it, without the rest of the state — its bignum center above all — for ordering a
    /// render by depth ([`deepest_frame_order`]). A unit test holds it to `sample(e).logmag`.
    pub(crate) fn logmag_at(&self, e: f64) -> f64 {
        let n = self.kfs.len();
        let i = (0..n).take_while(|&j| self.kfs[j].at <= e).last().unwrap_or(0);
        let Some(a) = self.kfs.get(i) else { return 0.0 };
        if e <= a.at + a.hold || i + 1 >= n {
            return a.logmag;
        }
        let b = &self.kfs[i + 1];
        let move_start = a.at + a.hold;
        let seg = (b.at - move_start).max(1.0e-9);
        let ease = b.ease.apply((e - move_start) / seg);
        a.logmag + (b.logmag - a.logmag) * ease
    }

    pub(crate) fn sample(&self, e: f64) -> Sampled {
        let n = self.kfs.len();
        // Current segment start = last keyframe whose reach-time is ≤ e.
        let mut i = 0;
        for (j, k) in self.kfs.iter().enumerate() {
            if k.at <= e {
                i = j;
            } else {
                break;
            }
        }
        let a = &self.kfs[i];
        let mk = |cx,
                  cy,
                  lm,
                  custom,
                  julia_c,
                  orbit,
                  max_iter,
                  palette,
                  dual_split,
                  ls,
                  phases,
                  rotate,
                  palette_offset,
                  masses,
                  mass_grid,
                  orbit_look,
                  julia_view,
                  mass_trails| Sampled {
            cx,
            cy,
            logmag: lm,
            fractal: a.fractal,
            custom,
            values_glide: self.values_glide,
            julia: a.julia,
            dual: a.dual,
            dual_split,
            julia_c,
            orbits: a.orbits,
            minimap: a.minimap,
            mass_markers: a.mass_markers,
            mass_grid,
            orbit,
            orbit_look,
            max_iter,
            palette,
            ls,
            phases,
            rotate,
            palette_offset,
            // Stepped at the keyframe, as the fractal is.
            coloring: a.coloring.clone(),
            masses,
            julia_view,
            mass_trails,
        };
        // Holding at `a` (or past the final keyframe): return its state unchanged.
        if e <= a.at + a.hold || i + 1 >= n {
            let pal = a.palette.map(|p| match &self.palettes[p] {
                TourPalette::Preset(i) => PaletteApply::Preset(*i),
                TourPalette::Stops(s) => PaletteApply::Stops(s.clone()),
            });
            return mk(
                a.cx.clone(),
                a.cy.clone(),
                a.logmag,
                a.custom.clone(),
                a.julia_c,
                a.orbit,
                a.max_iter,
                pal,
                a.dual_split,
                a.ls.clone(),
                a.phases,
                a.rotate,
                a.palette_offset,
                a.masses.clone(),
                a.mass_grid,
                a.orbit_look,
                a.julia_view.clone(),
                a.mass_trails,
            );
        }
        // Gliding a → b over its move window, with b's easing.
        let b = &self.kfs[i + 1];
        let move_start = a.at + a.hold;
        let seg = (b.at - move_start).max(1.0e-9);
        let ease = b.ease.apply((e - move_start) / seg);
        let lm = a.logmag + (b.logmag - a.logmag) * ease;
        // Precision from octaves (log2 mag) so it stays valid past f64's 1e308× ceiling.
        let octaves = (lm / std::f64::consts::LN_2).max(0.0).ceil() as u64;
        let p = fractadyne_core::precision_for_octaves(octaves);
        // Interpolate the Julia parameter c and the orbit point too, so the Julia set morphs (and
        // the orbit glides) smoothly between keyframes rather than jumping.
        let lerp2 = |x: (f64, f64), y: (f64, f64)| (x.0 + (y.0 - x.0) * ease, x.1 + (y.1 - x.1) * ease);
        let julia_c = match (a.julia_c, b.julia_c) {
            (Some(ja), Some(jb)) => Some(lerp2(ja, jb)),
            (x, _) => x,
        };
        // A custom formula's values glide too, where both keyframes have its text (format 4) and, if
        // it is sliced, tilt the same thing through the same point (format 5): its shader is the
        // same, so nothing compiles. Otherwise it steps at the keyframe (`CustomFormula::between`).
        let custom = match (&a.custom, &b.custom) {
            (Some(ca), Some(cb)) if self.values_glide => ca.between(cb, ease).map(std::sync::Arc::new).or_else(|| a.custom.clone()),
            (x, _) => x.clone(),
        };
        let orbit = match (a.orbit, b.orbit) {
            (Some(oa), Some(ob)) => Some(lerp2(oa, ob)),
            (x, _) => x,
        };
        // The dual split slides with the glide, so a tour can hand the Julia panel more room as it
        // moves into it rather than snapping at the keyframe.
        let dual_split = match (a.dual_split, b.dual_split) {
            (Some(sa), Some(sb)) => Some(sa + (sb - sa) * ease as f32),
            (x, _) => x,
        };
        // An L-system's angle turns and its drawing advances with the glide (the curve morphing,
        // the curve drawing itself on); its system and order change at the keyframe.
        let ls = LsTour {
            angle: match (a.ls.angle, b.ls.angle) {
                (Some(x), Some(y)) => Some(x + (y - x) * ease),
                (x, _) => x,
            },
            draw: match (a.ls.draw, b.ls.draw) {
                (Some(x), Some(y)) => Some(x + (y - x) * ease as f32),
                (x, _) => x,
            },
            ..a.ls.clone()
        };
        // Iteration budget: interpolate GEOMETRICALLY (in log space) — iteration cost grows with
        // depth like the zoom does, so a linear ramp would over-budget the whole first half of a
        // dive, which is exactly the "shallow frames cost minutes" failure per-keyframe budgets
        // exist to fix.
        let max_iter = match (a.max_iter, b.max_iter) {
            (Some(ia), Some(ib)) if ia != ib => {
                let l = (ia as f64).ln() + ((ib as f64).ln() - (ia as f64).ln()) * ease;
                Some(l.exp().round().clamp(1.0, u32::MAX as f64) as u32)
            }
            (Some(ia), _) => Some(ia),
            (None, x) => x,
        };
        // Palette: same index at both ends ⇒ pass the palette through untouched (a preset stays a
        // preset). Different ⇒ cross-fade the two gradients.
        let palette = match (a.palette, b.palette) {
            (Some(pa), Some(pb)) if pa != pb => Some(PaletteApply::Stops(TourPalette::blend(
                &self.palettes[pa],
                &self.palettes[pb],
                ease as f32,
            ))),
            (Some(pa), _) => Some(match &self.palettes[pa] {
                TourPalette::Preset(i) => PaletteApply::Preset(*i),
                TourPalette::Stops(s) => PaletteApply::Stops(s.clone()),
            }),
            (None, _) => None,
        };
        // ⭐A PINNED-CENTER GLIDE MUST RETURN THE CENTER EXACTLY. `lerp_bf(x, x, ease, p)` is not
        // the identity — it ROUNDS x to `p` bits, and `p` here is the precision of the CURRENT
        // interpolated depth, so a zoom dive's shallow entry rounds the destination center it will
        // spend the whole descent converging on. A rounded center is a genuinely DIFFERENT point,
        // and at a Misiurewicz center its true orbit escapes at a length set by the rounding
        // (measured, core test `escape_length_of_rounded_centre`: 78 bits → escape 625, 157 →
        // 94,126, 206 → 602,515, 300+ → survives). The grand tour's 626-sample reference — pinned
        // by reuse through the df32→floatexp crossover into `bla_skip=0`, ~90× frame cost and a
        // GPU device loss at 2:58 — was exactly `escape(round(centre, 78)) + 1`, and hold-e72's
        // mysterious 602,516-sample orbit was `escape(round(centre, 206)) + 1`. However good the
        // reference picker, it cannot beat a wrong input point.
        //
        // A genuine pan (a.c ≠ b.c) still interpolates at the depth precision: mid-pan centers are
        // transient (references re-anchor continuously) and every arrival point is a keyframe,
        // which the hold branch above returns EXACTLY.
        let (cx, cy) = if a.cx == b.cx && a.cy == b.cy {
            (a.cx.clone(), a.cy.clone())
        } else {
            (
                fractadyne_core::lerp_bf(&a.cx, &b.cx, ease, p),
                fractadyne_core::lerp_bf(&a.cy, &b.cy, ease, p),
            )
        };
        // The wave traps' phases turn with the glide (user 2026-11-25), unwrapped, so a keyframe at
        // 360 after one at 0 is one full turn.
        let phases = a.phases.lerp(b.phases, ease);
        // The view turns with the glide too, unwrapped: 0 then 360 is one full turn.
        let rotate = a.rotate + (b.rotate - a.rotate) * ease;
        // The palette's offset runs with the glide, unwrapped: 0 then 2 cycles the colors twice.
        let palette_offset = match (a.palette_offset, b.palette_offset) {
            (Some(x), Some(y)) => Some(x + (y - x) * ease),
            (x, _) => x,
        };
        // The masses glide where the two keyframes have as many under the same falloff (design/masses.md
        // §15); otherwise they step at the keyframe, as the fractal does.
        let masses = match (&a.masses, &b.masses) {
            (Some(ma), Some(mb)) => masses_between(ma, mb, ease).or_else(|| a.masses.clone()),
            (x, _) => x.clone(),
        };
        // The Julia pane glides as the camera does (format 12); the trails' fade and width glide, their
        // colors and comet step at the keyframe.
        let julia_view = match (&a.julia_view, &b.julia_view) {
            (Some(x), Some(y)) => Some(x.toward(y, ease)),
            (x, _) => x.clone(),
        };
        let mass_trails = match (a.mass_trails, b.mass_trails) {
            (Some(x), Some(y)) => Some(x.toward(&y, ease)),
            (x, _) => x,
        };
        mk(
            cx,
            cy,
            lm,
            custom,
            julia_c,
            orbit,
            max_iter,
            palette,
            dual_split,
            ls,
            phases,
            rotate,
            palette_offset,
            masses,
            a.mass_grid + (b.mass_grid - a.mass_grid) * ease,
            a.orbit_look.toward(&b.orbit_look, ease),
            julia_view,
            mass_trails,
        )
    }

    /// Is the camera stationary at time `e` — inside a keyframe's hold, or past the final one?
    /// A hold is the only part of a tour where the view is meant to be LOOKED at rather than
    /// traveled through, which is why it gets settled rendering and (under `Settled` pacing) as
    /// much time as it needs.
    /// The next keyframe HOLD whose window starts after `e`: its `(at, until)` in tour seconds.
    /// The hold-prefetch (`playback_hold_prefetch`) uses this to start the hold's full-ask
    /// reference build DURING the glide toward it; `sample(at)` supplies the destination camera
    /// and per-keyframe iteration ask, so `Kf` itself stays private to this module.
    pub(crate) fn next_hold_after(&self, e: f64) -> Option<(f64, f64)> {
        self.kfs.iter().find(|k| k.at > e && k.hold > 0.0).map(|k| (k.at, k.at + k.hold))
    }

    pub(crate) fn holding_at(&self, e: f64) -> (bool, usize) {
        let n = self.kfs.len();
        let mut i = 0;
        for (j, k) in self.kfs.iter().enumerate() {
            if k.at <= e {
                i = j;
            } else {
                break;
            }
        }
        match self.kfs.get(i) {
            Some(a) => (e <= a.at + a.hold || i + 1 >= n, i),
            None => (true, 0),
        }
    }

    /// Tour times worth validating: every keyframe that HOLDS, sampled near the end of its hold.
    /// A hold is where the camera stops for the viewer to look, so it is both the most demanding
    /// moment for the renderer (the view has had the whole hold to resolve) and the only one where
    /// a stale or starved frame is unambiguously a defect rather than motion.
    pub(crate) fn hold_checkpoints(&self) -> Vec<(f64, String)> {
        self.kfs
            .iter()
            .filter(|k| k.hold > 0.0)
            .map(|k| (k.at + k.hold * 0.9, k.id.clone()))
            .collect()
    }

    /// Find a chapter by `--segment` token: id or title (case-insensitive, also a unique prefix),
    /// or a 1-based index. Returns the matching segment, or a message listing what's available.
    pub(crate) fn find_segment(&self, token: &str) -> Result<&Segment, String> {
        let t = token.trim();
        let avail = || {
            self.segments
                .iter()
                .enumerate()
                .map(|(i, s)| format!("  {}. {} ({:.1}–{:.1}s)", i + 1, s.id, s.start, s.end))
                .collect::<Vec<_>>()
                .join("\n")
        };
        if self.segments.is_empty() {
            return Err(format!("--segment {t}: this script defines no [[segment]] chapters"));
        }
        if let Ok(n) = t.parse::<usize>() {
            return self
                .segments
                .get(n.wrapping_sub(1))
                .ok_or_else(|| format!("--segment {n}: out of range. Chapters:\n{}", avail()));
        }
        let eq = |a: &str| a.eq_ignore_ascii_case(t);
        self.segments
            .iter()
            .find(|s| eq(&s.id) || eq(&s.title))
            .or_else(|| {
                let lower = t.to_ascii_lowercase();
                let mut it = self.segments.iter().filter(|s| {
                    s.id.to_ascii_lowercase().starts_with(&lower)
                        || s.title.to_ascii_lowercase().starts_with(&lower)
                });
                match (it.next(), it.next()) {
                    (Some(s), None) => Some(s), // unique prefix
                    _ => None,
                }
            })
            .ok_or_else(|| format!("--segment \"{t}\": no such chapter. Chapters:\n{}", avail()))
    }
}

/// Blit a laid-out galley's glyph coverage as `color` (× `alpha`, straight over) onto a
/// **linear-RGBA** buffer, top-left at `(bx, by)` in frame pixels. `ppp` maps galley points to
/// atlas texels. Caller passes the atlas (one clone) so repeated calls don't re-clone it.
#[allow(clippy::too_many_arguments)] // TODO (hygiene stage 7d): an overlay module of its own
fn blit_galley(
    atlas: &egui::epaint::FontImage, px: &mut [f32], w: u32, h: u32, galley: &egui::Galley,
    bx: f32, by: f32, ppp: f32, color: [f32; 3], alpha: f32,
) {
    let aw = atlas.size[0];
    for row in &galley.rows {
        for g in &row.glyphs {
            let uv = g.uv_rect;
            if uv.max[0] <= uv.min[0] || uv.max[1] <= uv.min[1] {
                continue;
            }
            let ox = (bx + (g.pos.x + uv.offset.x) * ppp).round() as i32;
            let oy = (by + (g.pos.y + uv.offset.y) * ppp).round() as i32;
            for ty in uv.min[1]..uv.max[1] {
                for tx in uv.min[0]..uv.max[0] {
                    let cov = atlas.pixels[ty as usize * aw + tx as usize] * alpha;
                    if cov <= 0.0 {
                        continue;
                    }
                    let dx = ox + (tx - uv.min[0]) as i32;
                    let dy = oy + (ty - uv.min[1]) as i32;
                    if dx < 0 || dy < 0 || dx >= w as i32 || dy >= h as i32 {
                        continue;
                    }
                    let i = (dy as usize * w as usize + dx as usize) * 4;
                    px[i] = color[0] * cov + px[i] * (1.0 - cov);
                    px[i + 1] = color[1] * cov + px[i + 1] * (1.0 - cov);
                    px[i + 2] = color[2] * cov + px[i + 2] * (1.0 - cov);
                }
            }
        }
    }
}

/// Multiply a rectangular region toward black (the soft backing behind annotation text).
#[allow(clippy::too_many_arguments)] // TODO (hygiene stage 7d): an overlay module of its own
fn fill_dark(px: &mut [f32], w: u32, h: u32, x0: f32, y0: f32, x1: f32, y1: f32, amount: f32) {
    let (rx0, ry0) = (x0.max(0.0) as u32, y0.max(0.0) as u32);
    let (rx1, ry1) = ((x1.min(w as f32)) as u32, (y1.min(h as f32)) as u32);
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            let i = (y as usize * w as usize + x as usize) * 4;
            px[i] *= 1.0 - amount;
            px[i + 1] *= 1.0 - amount;
            px[i + 2] *= 1.0 - amount;
        }
    }
}

fn blend_px(px: &mut [f32], w: u32, h: u32, x: i32, y: i32, color: [f32; 3], a: f32) {
    if a <= 0.0 || x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let i = (y as usize * w as usize + x as usize) * 4;
    px[i] = color[0] * a + px[i] * (1.0 - a);
    px[i + 1] = color[1] * a + px[i + 1] * (1.0 - a);
    px[i + 2] = color[2] * a + px[i + 2] * (1.0 - a);
}

/// Anti-aliased ring outline (marker) of radius `r`, line width `thick`.
#[allow(clippy::too_many_arguments)] // TODO (hygiene stage 7d): an overlay module of its own
fn draw_ring(px: &mut [f32], w: u32, h: u32, cx: f32, cy: f32, r: f32, thick: f32, color: [f32; 3], alpha: f32) {
    let lo = (cx - r - thick).floor() as i32;
    let hi = (cx + r + thick).ceil() as i32;
    let lo_y = (cy - r - thick).floor() as i32;
    let hi_y = (cy + r + thick).ceil() as i32;
    for y in lo_y..=hi_y {
        for x in lo..=hi {
            let d = (((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt() - r).abs();
            let a = (1.0 - (d - thick * 0.5).max(0.0)).clamp(0.0, 1.0);
            blend_px(px, w, h, x, y, color, a * alpha);
        }
    }
}

/// A short 2-px-ish leader line from `(x0,y0)` to `(x1,y1)`.
#[allow(clippy::too_many_arguments)] // TODO (hygiene stage 7d): an overlay module of its own
fn draw_line(px: &mut [f32], w: u32, h: u32, x0: f32, y0: f32, x1: f32, y1: f32, color: [f32; 3], alpha: f32) {
    let steps = ((x1 - x0).abs().max((y1 - y0).abs())).ceil().max(1.0) as i32;
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let x = (x0 + (x1 - x0) * t).round() as i32;
        let y = (y0 + (y1 - y0) * t).round() as i32;
        for ( dx, dy) in [(0, 0), (1, 0), (0, 1)] {
            blend_px(px, w, h, x + dx, y + dy, color, alpha);
        }
    }
}

/// Burn a caption into a **linear-RGBA** export frame — the offscreen equivalent of
/// `draw_captions`: a soft dark backing rect + white text (× `alpha`), wrapped and centered on the
/// caption's screen anchor. `atlas` is the (pre-cloned) egui font atlas.
/// Returns the caption's backing rect (device pixels) so callouts can avoid it, or `None` if not drawn.
fn stamp_caption(ctx: &egui::Context, px: &mut [f32], w: u32, h: u32, cap: &Caption, alpha: f32) -> Option<egui::Rect> {
    if alpha <= 0.0 || w == 0 || h == 0 {
        return None;
    }
    let ppp = ctx.pixels_per_point();
    let pts = (cap.size * (h as f32 / 1080.0) / ppp).max(1.0);
    let galley = ctx.fonts(|f| {
        f.layout(cap.text.clone(), egui::FontId::proportional(pts), egui::Color32::WHITE, w as f32 * 0.8 / ppp)
    });
    let (gw, gh) = (galley.size().x * ppp, galley.size().y * ppp);
    let bx = w as f32 * 0.5 - gw * 0.5;
    let by = match cap.pos {
        CaptionPos::Top => h as f32 * 0.07,
        CaptionPos::Center => h as f32 * 0.5 - gh * 0.5,
        CaptionPos::Bottom => h as f32 * 0.91 - gh,
    };
    let pad = 12.0 * (h as f32 / 1080.0);
    fill_dark(px, w, h, bx - pad, by - pad, bx + gw + pad, by + gh + pad, (alpha * 0.5).min(1.0));
    // Clone the atlas AFTER layout so it contains this text's glyphs (egui fills it lazily).
    ctx.fonts(|f| blit_galley(&f.image(), px, w, h, &galley, bx, by, ppp, [1.0, 1.0, 1.0], alpha));
    Some(egui::Rect::from_min_max(egui::pos2(bx - pad, by - pad), egui::pos2(bx + gw + pad, by + gh + pad)))
}

/// Burn a small location HUD — zoom level + center coordinates — into the top-left of an export
/// frame, over a soft dark backing. The zoom line is amber (brand accent); the coordinate lines are
/// light gray monospace. `vp` supplies the arbitrary-precision center + zoom for the current frame.
/// Pre-rasterized location HUD (dark panel + zoom/coordinate text): premultiplied **linear** RGBA at
/// its export scale, plus the top-left pixel position. Built on the main thread (needs the egui font
/// atlas) so it can be blitted by the ctx-less export worker — like the brand watermark. The live
/// view / tour frames build and blit it in one step via [`stamp_location`].
pub(crate) struct HudOverlay {
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
    pub px: Vec<f32>, // interleaved RGBA, premultiplied, linear
}

/// Rasterize the location HUD for an image of height `img_h` into a standalone overlay.
pub(crate) fn build_location_overlay(
    ctx: &egui::Context,
    vp: &fractadyne_core::Viewport,
    img_h: u32,
) -> Option<HudOverlay> {
    if img_h == 0 {
        return None;
    }
    let log2mag = vp.log2_magnification();
    let lines = [
        format!("zoom {}\u{00d7}", crate::fmt_zoom_log2(log2mag)),
        format!("re {}", crate::fmt_coord_deep(&vp.center_x, log2mag)),
        format!("im {}", crate::fmt_coord_deep(&vp.center_y, log2mag)),
    ];
    let scale = img_h as f32 / 1080.0;
    let ppp = ctx.pixels_per_point();
    let pts = (15.0 * scale / ppp).max(1.0);
    let font = egui::FontId::monospace(pts);
    let galleys: Vec<_> = lines
        .iter()
        .map(|t| ctx.fonts(|f| f.layout_no_wrap(t.clone(), font.clone(), egui::Color32::WHITE)))
        .collect();
    let line_h = galleys.iter().map(|g| g.size().y).fold(0.0f32, f32::max) * ppp;
    let maxw = galleys.iter().map(|g| g.size().x).fold(0.0f32, f32::max) * ppp;
    let pad = 8.0 * scale;
    let margin = 16.0 * scale;
    let bw = (maxw + 2.0 * pad).ceil().max(1.0) as usize;
    let bh = (line_h * galleys.len() as f32 + 2.0 * pad).ceil().max(1.0) as usize;
    // Local premultiplied-linear buffer seeded with the translucent dark panel (black, α = 0.5).
    let mut px = vec![0.0f32; bw * bh * 4];
    for p in px.chunks_exact_mut(4) {
        p[3] = 0.5; // premult black (rgb already 0)
    }
    let amber = {
        let c = egui::Rgba::from(crate::theme::BRAND_ACCENT);
        [c.r(), c.g(), c.b()]
    };
    ctx.fonts(|f| {
        let atlas = f.image();
        let aw = atlas.size[0];
        for (li, g) in galleys.iter().enumerate() {
            let color = if li == 0 { amber } else { [0.85, 0.86, 0.88] };
            let by = pad + li as f32 * line_h;
            for row in &g.rows {
                for gl in &row.glyphs {
                    let uv = gl.uv_rect;
                    if uv.max[0] <= uv.min[0] || uv.max[1] <= uv.min[1] {
                        continue;
                    }
                    let ox = (pad + (gl.pos.x + uv.offset.x) * ppp).round() as i32;
                    let oy = (by + (gl.pos.y + uv.offset.y) * ppp).round() as i32;
                    for ty in uv.min[1]..uv.max[1] {
                        for tx in uv.min[0]..uv.max[0] {
                            let cov = atlas.pixels[ty as usize * aw + tx as usize];
                            if cov <= 0.0 {
                                continue;
                            }
                            let dx = ox + (tx - uv.min[0]) as i32;
                            let dy = oy + (ty - uv.min[1]) as i32;
                            if dx < 0 || dy < 0 || dx >= bw as i32 || dy >= bh as i32 {
                                continue;
                            }
                            let i = (dy as usize * bw + dx as usize) * 4;
                            // premult text (color·cov, cov) OVER the current premult pixel.
                            let inv = 1.0 - cov;
                            px[i] = color[0] * cov + px[i] * inv;
                            px[i + 1] = color[1] * cov + px[i + 1] * inv;
                            px[i + 2] = color[2] * cov + px[i + 2] * inv;
                            px[i + 3] = cov + px[i + 3] * inv;
                        }
                    }
                }
            }
        }
    });
    Some(HudOverlay { x: (margin - pad).round() as i32, y: (margin - pad).round() as i32, w: bw, h: bh, px })
}

/// Composite a pre-built HUD overlay onto a linear RGBA frame buffer (no egui context needed).
pub(crate) fn blit_location_overlay(frame: &mut [f32], w: u32, h: u32, ov: &HudOverlay) {
    for dy in 0..ov.h as i32 {
        let iy = ov.y + dy;
        if iy < 0 || iy >= h as i32 {
            continue;
        }
        for dx in 0..ov.w as i32 {
            let ix = ov.x + dx;
            if ix < 0 || ix >= w as i32 {
                continue;
            }
            let s = (dy as usize * ov.w + dx as usize) * 4;
            let a = ov.px[s + 3];
            if a <= 0.0 {
                continue;
            }
            let d = (iy as usize * w as usize + ix as usize) * 4;
            let inv = 1.0 - a;
            frame[d] = ov.px[s] + frame[d] * inv;
            frame[d + 1] = ov.px[s + 1] + frame[d + 1] * inv;
            frame[d + 2] = ov.px[s + 2] + frame[d + 2] * inv;
        }
    }
}

/// Build + blit the location HUD in one step (live view / tour frames, which have the egui context).
pub(crate) fn stamp_location(ctx: &egui::Context, px: &mut [f32], w: u32, h: u32, vp: &fractadyne_core::Viewport) {
    if let Some(ov) = build_location_overlay(ctx, vp, h) {
        blit_location_overlay(px, w, h, &ov);
    }
}

/// Burn a callout (marker ring + leader line + label) at the target's frame pixel `(vpx, vpy)`.
/// Pick a top-left for a callout label near `anchor` that stays inside `bounds` and doesn't
/// overlap any label already placed this frame (`placed`). Tries the four diagonal positions
/// around the marker (up-right preferred), then nudges vertically as a fallback so several
/// callouts firing at once don't stack on top of each other. The chosen rect is pushed onto
/// `placed`. All coordinates share one space (egui points for the live view, device pixels for
/// export); the caller supplies the matching `off`/`pad`.
fn place_callout_label(
    anchor: egui::Pos2,
    sz: egui::Vec2,
    bounds: egui::Rect,
    off: f32,
    pad: egui::Vec2,
    placed: &mut Vec<egui::Rect>,
) -> egui::Pos2 {
    let candidates = [
        egui::pos2(anchor.x + off, anchor.y - off - sz.y), // up-right (preferred)
        egui::pos2(anchor.x - off - sz.x, anchor.y - off - sz.y), // up-left
        egui::pos2(anchor.x + off, anchor.y + off),        // down-right
        egui::pos2(anchor.x - off - sz.x, anchor.y + off), // down-left
    ];
    let rect_at = |lp: egui::Pos2| egui::Rect::from_min_size(lp - pad, sz + pad * 2.0);
    let inside = |r: egui::Rect| {
        r.min.x >= bounds.min.x && r.min.y >= bounds.min.y && r.max.x <= bounds.max.x && r.max.y <= bounds.max.y
    };
    for &lp in &candidates {
        let r = rect_at(lp);
        if inside(r) && !placed.iter().any(|p| p.intersects(r)) {
            placed.push(r);
            return lp;
        }
    }
    // Fallback: from the preferred spot (clamped into bounds), step down until clear — bounded so
    // it always terminates; wraps back to the top if it runs off the bottom.
    let mut lp = candidates[0];
    // Clamp x into [left margin, right margin]; the upper bound must not fall below the lower one
    // (a label wider than the frame — e.g. a tiny preview render — would otherwise invert the
    // clamp bounds and panic). `.max(lo)` pins it to the left margin in that degenerate case.
    let lo_x = bounds.min.x + pad.x + 2.0;
    lp.x = lp.x.clamp(lo_x, (bounds.max.x - sz.x - pad.x - 2.0).max(lo_x));
    lp.y = lp.y.max(bounds.min.y + pad.y + 2.0);
    let step = sz.y + pad.y * 2.0 + 4.0;
    for _ in 0..24 {
        if !placed.iter().any(|p| p.intersects(rect_at(lp))) {
            break;
        }
        lp.y += step;
        if rect_at(lp).max.y > bounds.max.y {
            lp.y = bounds.min.y + pad.y + 2.0;
        }
    }
    placed.push(rect_at(lp));
    lp
}

#[allow(clippy::too_many_arguments)] // TODO (hygiene stage 7d): an overlay module of its own
fn stamp_callout(
    ctx: &egui::Context,
    px: &mut [f32],
    w: u32,
    h: u32,
    co: &Callout,
    vpx: f32,
    vpy: f32,
    alpha: f32,
    placed: &mut Vec<egui::Rect>,
) {
    if alpha <= 0.0 {
        return;
    }
    let ppp = ctx.pixels_per_point();
    let s = (h as f32 / 1080.0).max(0.4); // scale annotation geometry to the frame
    let accent = {
        let c = egui::Rgba::from(crate::theme::BRAND_ACCENT);
        [c.r(), c.g(), c.b()]
    };
    draw_ring(px, w, h, vpx, vpy, 7.0 * s, 2.0 * s, accent, alpha);
    let pts = (co.size * s / ppp).max(1.0);
    let galley = ctx.fonts(|f| f.layout_no_wrap(co.text.clone(), egui::FontId::proportional(pts), egui::Color32::WHITE));
    let (gw, gh) = (galley.size().x * ppp, galley.size().y * ppp);
    let off = 16.0 * s;
    let pad = 6.0 * s;
    // Place the label so concurrent callouts don't overlap (up-right preferred; nudged otherwise).
    let lp = place_callout_label(
        egui::pos2(vpx, vpy),
        egui::vec2(gw, gh),
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(w as f32, h as f32)),
        off,
        egui::vec2(pad, pad),
        placed,
    );
    let (bx, by) = (lp.x, lp.y);
    draw_line(px, w, h, vpx, vpy, bx + gw * 0.5, by + gh * 0.5, accent, alpha * 0.9);
    fill_dark(px, w, h, bx - pad, by - pad, bx + gw + pad, by + gh + pad, (alpha * 0.55).min(1.0));
    ctx.fonts(|f| blit_galley(&f.image(), px, w, h, &galley, bx, by, ppp, [1.0, 1.0, 1.0], alpha));
}

/// The farthest out a tour may frame the Julia pane: a millionth of its start (the zoom's log10).
const JULIA_VIEW_LOG10_MIN: f64 = -6.0;

/// The Julia pane's framing at keyframe `k` (format 12): what it states over what the keyframes before
/// it framed (`text`: center, zoom and turn as written, `None` until one frames it), parsed at the
/// camera's precision or the pane's own depth's, whichever is finer. `None` while none has.
fn tour_julia_view(
    id: &str,
    k: &KeyframeFile,
    text: &mut Option<(String, String, String, f64)>,
    prec: usize,
    version: u32,
) -> Result<Option<JuliaView>, String> {
    let named = [
        ("julia_view_re", k.julia_view_re.is_some()),
        ("julia_view_im", k.julia_view_im.is_some()),
        ("julia_view_zoom", k.julia_view_zoom.is_some()),
        ("julia_view_rotate", k.julia_view_rotate.is_some()),
    ];
    if let Some((key, _)) = named.iter().find(|(_, on)| *on) {
        if version < FRAMING_FORMAT {
            return Err(format!(
                "keyframe {id}: `{key}` needs format_version = {FRAMING_FORMAT}"
            ));
        }
        let (mut re, mut im, mut zoom, mut turn) = text
            .take()
            .unwrap_or_else(|| ("0".into(), "0".into(), "1".into(), 0.0));
        match (&k.julia_view_re, &k.julia_view_im) {
            (Some(r), Some(i)) => (re, im) = (r.clone(), i.clone()),
            (None, None) => {}
            _ => {
                return Err(format!(
                    "keyframe {id}: `julia_view_re` and `julia_view_im` must be given together"
                ))
            }
        }
        if let Some(z) = &k.julia_view_zoom {
            zoom = z.as_string();
        }
        if let Some(r) = k.julia_view_rotate {
            if !r.is_finite() {
                return Err(format!(
                    "keyframe {id}: julia_view_rotate = {r} is not an angle"
                ));
            }
            turn = r;
        }
        *text = Some((re, im, zoom, turn));
    }
    let Some((re, im, zoom, turn)) = text.as_ref() else {
        return Ok(None);
    };
    let l10 = parse_zoom_log10(zoom).map_err(|e| format!("keyframe {id}: julia_view_{e}"))?;
    if l10 < JULIA_VIEW_LOG10_MIN {
        return Err(format!(
            "keyframe {id}: julia_view_zoom = {zoom} is farther out than 1e{JULIA_VIEW_LOG10_MIN}"
        ));
    }
    let logmag = l10 * std::f64::consts::LN_10;
    let own = fractadyne_core::precision_for_octaves(
        (logmag / std::f64::consts::LN_2).max(0.0).ceil() as u64,
    );
    let p = prec.max(own);
    let cx = fractadyne_core::parse_real_expr(re, p)
        .map_err(|e| format!("keyframe {id}: invalid coordinate julia_view_re = \"{re}\": {e}"))?;
    let cy = fractadyne_core::parse_real_expr(im, p)
        .map_err(|e| format!("keyframe {id}: invalid coordinate julia_view_im = \"{im}\": {e}"))?;
    Ok(Some(JuliaView {
        cx,
        cy,
        logmag,
        rotate: *turn,
    }))
}

/// The masses' trails at keyframe `k` (format 12, design/masses.md §21): whether they show and how,
/// what it states over what the keyframes before it said.
fn tour_trails(
    id: &str,
    k: &KeyframeFile,
    on: &mut bool,
    look: &mut crate::mass_motion::TrailLook,
    version: u32,
) -> Result<(), String> {
    use crate::mass_motion::{trail_colors_of, TRAIL_WIDTH_MAX, TRAIL_WIDTH_MIN};
    let named = [
        ("mass_trails", k.mass_trails.is_some()),
        ("mass_trail_colors", k.mass_trail_colors.is_some()),
        ("mass_trail_fade", k.mass_trail_fade.is_some()),
        ("mass_trail_width", k.mass_trail_width.is_some()),
        ("mass_trail_comet", k.mass_trail_comet.is_some()),
    ];
    if let Some((key, _)) = named.iter().find(|(_, stated)| *stated) {
        if version < FRAMING_FORMAT {
            return Err(format!(
                "keyframe {id}: `{key}` needs format_version = {FRAMING_FORMAT}"
            ));
        }
    }
    if let Some(v) = k.mass_trails {
        *on = v;
    }
    if let Some(c) = &k.mass_trail_colors {
        look.colors = trail_colors_of(c).ok_or_else(|| {
            format!("keyframe {id}: mass_trail_colors = \"{c}\" — \"white\", \"picture\" or a palette's id or name")
        })?;
    }
    if let Some(f) = k.mass_trail_fade {
        if !(0.0..=1.0).contains(&f) {
            return Err(format!(
                "keyframe {id}: mass_trail_fade = {f} — from 0 (none) to 1 (to nothing)"
            ));
        }
        look.fade = f;
    }
    if let Some(w) = k.mass_trail_width {
        if !(TRAIL_WIDTH_MIN..=TRAIL_WIDTH_MAX).contains(&w) {
            return Err(format!("keyframe {id}: mass_trail_width = {w} — from {TRAIL_WIDTH_MIN} to {TRAIL_WIDTH_MAX}"));
        }
        look.width = w;
    }
    if let Some(c) = k.mass_trail_comet {
        look.comet = c;
    }
    Ok(())
}

/// How a keyframe says its orbit is drawn (format 10), over `look`, what the keyframes before it said.
fn tour_orbit_look(id: &str, k: &KeyframeFile, look: OrbitLook, version: u32) -> Result<OrbitLook, String> {
    let mut look = look;
    let named = [
        ("orbit_steps", k.orbit_steps.is_some()),
        ("orbit_count", k.orbit_count.is_some()),
        ("orbit_to", k.orbit_to.is_some()),
        ("orbit_style", k.orbit_style.is_some()),
        ("orbit_unbent", k.orbit_unbent.is_some()),
    ];
    if let Some((name, _)) = named.iter().find(|(_, set)| *set).filter(|_| version < ORBIT_LOOK_FORMAT) {
        return Err(format!("keyframe {id}: `{name}` needs format_version = {ORBIT_LOOK_FORMAT}"));
    }
    if let Some(n) = k.orbit_steps {
        if !(1.0..=crate::orbit_marks::STEPS_MAX).contains(&n) {
            return Err(format!("keyframe {id}: orbit_steps = {n} — from 1 to {}", crate::orbit_marks::STEPS_MAX));
        }
        look.steps = n;
    }
    if let Some(n) = k.orbit_count {
        if !(1..=crate::orbit_marks::COUNT_MAX).contains(&n) {
            return Err(format!("keyframe {id}: orbit_count = {n} — from 1 to {}", crate::orbit_marks::COUNT_MAX));
        }
        look.count = n;
    }
    if let Some([x, y]) = k.orbit_to {
        if !(x.is_finite() && y.is_finite()) {
            return Err(format!("keyframe {id}: orbit_to is two finite numbers, [re, im]"));
        }
        look.to = Some((x, y));
    }
    match k.orbit_style.as_deref() {
        None => {}
        Some("path") => look.dots = false,
        Some("dots") => look.dots = true,
        Some(other) => return Err(format!("keyframe {id}: orbit_style \"{other}\" — \"path\" or \"dots\"")),
    }
    if let Some(u) = k.orbit_unbent {
        look.unbent = u;
    }
    Ok(look)
}

/// Resolve one `[[palette]]` definition into gradient stops (or a preset reference).
fn resolve_palette_def(p: &PaletteFile) -> Result<TourPalette, String> {
    if let Some(spec) = &p.preset {
        let idx = preset_index(spec)
            .ok_or_else(|| format!("palette \"{}\": unknown preset \"{spec}\"", p.id))?;
        return Ok(TourPalette::Preset(idx));
    }
    if p.stops.is_empty() {
        return Err(format!("palette \"{}\": needs either `preset` or `stops`", p.id));
    }
    if p.stops.len() > fractadyne_color::MAX_STOPS {
        return Err(format!(
            "palette \"{}\": {} stops, but at most {} are supported",
            p.id,
            p.stops.len(),
            fractadyne_color::MAX_STOPS
        ));
    }
    let mut stops = Vec::with_capacity(p.stops.len());
    for s in &p.stops {
        let c = parse_hex_color(&s.color)
            .ok_or_else(|| format!("palette \"{}\": color \"{}\" is not #rrggbb", p.id, s.color))?;
        stops.push([s.at.clamp(0.0, 1.0) as f32, c[0], c[1], c[2]]);
    }
    stops.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap_or(std::cmp::Ordering::Equal));
    Ok(TourPalette::Stops(stops))
}

/// Built-in preset by id, name (ASCII case ignored) or an older build's number for it.
fn preset_index(spec: &str) -> Option<usize> {
    fractadyne_color::preset_by_spec(spec)
}

/// `#rrggbb` (or bare `rrggbb`) → linear RGB, matching how the presets store their colors.
fn parse_hex_color(s: &str) -> Option<[f32; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let srgb_to_linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([
        srgb_to_linear(((v >> 16) & 0xff) as f32 / 255.0),
        srgb_to_linear(((v >> 8) & 0xff) as f32 / 255.0),
        srgb_to_linear((v & 0xff) as f32 / 255.0),
    ])
}

/// Resolve a parsed v2 script into a playable tour: keyframe times validated against each other,
/// centers and zooms parsed at enough precision for the depth they're viewed at, `[[location]]` /
/// `[[palette]]` references dereferenced, annotations split by kind, chapters closed off. Errors
/// name the offending element (its `id`, or `#index` when it has none) so a broken script says
/// exactly what to fix.
fn resolve_script(sf: ScriptFile, bench: Option<Bench>) -> Result<Playback, String> {
    use std::collections::HashMap;
    if sf.keyframe.is_empty() {
        return Err("script has no [[keyframe]] — a tour needs at least one".to_string());
    }
    // --- named locations ---
    let mut locs: HashMap<&str, &LocationFile> = HashMap::new();
    for l in &sf.location {
        if locs.insert(l.id.as_str(), l).is_some() {
            return Err(format!("duplicate [[location]] id \"{}\"", l.id));
        }
    }
    // --- named palettes (a keyframe may also name a preset directly, appended on demand) ---
    let mut palettes: Vec<TourPalette> = Vec::new();
    let mut pal_ids: HashMap<String, usize> = HashMap::new();
    for p in &sf.palette {
        let resolved = resolve_palette_def(p)?;
        if pal_ids.contains_key(&p.id) {
            return Err(format!("duplicate [[palette]] id \"{}\"", p.id));
        }
        pal_ids.insert(p.id.clone(), palettes.len());
        palettes.push(resolved);
    }

    // --- keyframes ---
    // PRE-PASS: the deepest zoom anywhere in the tour. Every center is then parsed at THAT
    // precision, not at its own keyframe's.
    //
    // Parsing each center at its own depth looks right and is badly wrong: the camera interpolates
    // BETWEEN keyframes, so a glide from 1e30× to 1e55× is limited by the 1e30× endpoint's
    // precision. The spar coordinate carries 120 digits; parsed at 1e30×'s ~140 bits it loses the
    // rest, and by 1e55× the resulting center error is larger than the whole view span — the camera
    // is pointed somewhere else entirely. Measured live: every reference along that glide escaped
    // after 626 samples (a point nowhere near the set boundary), the prefetch queue rebuilt one
    // 13,529 times in six minutes, and the run ended in a lost GPU device. The lookahead makes it
    // worse still, since it targets depths ahead of the current view.
    let deepest_octaves = {
        let (mut zoom, mut deepest) = (None::<String>, 0.0f64);
        for k in &sf.keyframe {
            if let Some(z) = &k.zoom {
                zoom = Some(z.as_string());
            } else if let Some(z) = k
                .location
                .as_ref()
                .and_then(|n| locs.get(n.as_str()))
                .and_then(|l| l.zoom.as_ref())
            {
                zoom = Some(z.as_string());
            }
            if let Some(z) = &zoom {
                // A malformed zoom is reported by the main pass, with the keyframe's id attached.
                if let Ok(l10) = parse_zoom_log10(z) {
                    deepest = deepest.max(l10.max(0.0) * std::f64::consts::LN_10);
                }
            }
        }
        (deepest / std::f64::consts::LN_2).max(0.0).ceil() as u64
    };
    let center_prec = fractadyne_core::precision_for_octaves(deepest_octaves);
    let mut kfs: Vec<Kf> = Vec::with_capacity(sf.keyframe.len());
    let mut prev_end = 0.0f64; // when the previous keyframe finishes holding
    let mut center: Option<(String, String)> = None;
    let mut zoom: Option<String> = None;
    // State inherited forward until a keyframe changes it.
    let mut fractal = FractalKind::Mandelbrot;
    let mut custom: Option<std::sync::Arc<crate::custom_formula::CustomFormula>> = None;
    // Each distinct (formula, parameters) compiled once: a keyframe that restates the formula in
    // force must not generate and validate its shader again.
    let mut compiled: Vec<std::sync::Arc<crate::custom_formula::CustomFormula>> = Vec::new();
    let (mut julia, mut dual, mut julia_c, mut orbits, mut orbit) = (false, false, None, false, None);
    let mut dual_split: Option<f32> = None;
    let mut minimap = false;
    let mut mass_markers = false;
    let mut mass_grid = 0.0f64;
    // The Julia pane's framing as written (format 12): its center, zoom and turn, `None` until a
    // keyframe frames it; and the trails, whether shown and how.
    let mut julia_view_text: Option<(String, String, String, f64)> = None;
    let mut trails_on = false;
    let mut trail_look = crate::mass_motion::TrailLook::default();
    let mut orbit_look = OrbitLook::default();
    let (mut max_iter, mut palette): (Option<u32>, Option<usize>) = (None, None);
    let mut ls = LsTour::default();
    let mut phases = TrapPhases::default();
    let mut rotate = 0.0f64;
    let mut palette_offset: Option<f64> = None;
    let mut coloring: Option<std::sync::Arc<Vec<(String, String)>>> = None;
    let mut masses: Option<fractadyne_core::masses::Masses> = None;
    // The mirrors and lenses in force (format 11), put on the masses after each keyframe's
    // (`with_elements`).
    let mut optics =
        fractadyne_core::optics::Optics::new([], fractadyne_core::optics::SOFTNESS_DEFAULT);
    for (i, k) in sf.keyframe.iter().enumerate() {
        let id = k.id.clone().unwrap_or_else(|| format!("#{}", i + 1));
        let at = match k.t {
            Some(t) if t.is_finite() && t >= 0.0 => t,
            Some(t) => return Err(format!("keyframe {id}: t = {t} is not a valid time")),
            None if i == 0 => 0.0,
            None => {
                return Err(format!(
                    "keyframe {id}: `t` is required — the absolute second the camera arrives here"
                ))
            }
        };
        if at < prev_end - 1.0e-9 {
            return Err(format!(
                "keyframe {id}: t = {at} is before the previous keyframe finishes holding \
                 ({prev_end}). Keyframe times are absolute seconds from the start of the tour."
            ));
        }
        let hold = k.hold.max(0.0);
        prev_end = at + hold;
        // Center: a named location, an inline pair, or inherited from the previous keyframe.
        let loc = match &k.location {
            Some(name) => Some(
                *locs
                    .get(name.as_str())
                    .ok_or_else(|| format!("keyframe {id}: unknown location \"{name}\""))?,
            ),
            None => None,
        };
        if let Some(l) = loc {
            center = Some((l.re.clone(), l.im.clone()));
        }
        match (&k.re, &k.im) {
            (Some(re), Some(im)) => center = Some((re.clone(), im.clone())),
            (None, None) => {}
            _ => return Err(format!("keyframe {id}: `re` and `im` must be given together")),
        }
        // Zoom: explicit wins over the named location's default, else inherited, else 1×.
        if let Some(z) = &k.zoom {
            zoom = Some(z.as_string());
        } else if let Some(z) = loc.and_then(|l| l.zoom.as_ref()) {
            zoom = Some(z.as_string());
        }
        // (log₁₀ of the magnification; clamped to 1× below for an escape-time family.)
        let zoom_log10 = match &zoom {
            Some(z) => parse_zoom_log10(z).map_err(|e| format!("keyframe {id}: {e}"))?,
            None => 0.0,
        };
        // Parse the center at the DEEPEST depth the tour reaches (see `center_prec` above), not at
        // this keyframe's — the camera interpolates between keyframes and the lookahead builds
        // references for depths ahead of the current one, so a shallow keyframe's center still has
        // to carry the digits a deep neighbor needs. An exact rational like (37+16i)/100 is only
        // as good as the bits it is evaluated to, which is the same argument.
        let prec = center_prec;
        let (re, im) = center
            .clone()
            .unwrap_or_else(|| ("-0.5".to_string(), "0.0".to_string()));
        let cx = fractadyne_core::parse_real_expr(&re, prec)
            .map_err(|e| format!("keyframe {id}: invalid coordinate re = \"{re}\": {e}"))?;
        let cy = fractadyne_core::parse_real_expr(&im, prec)
            .map_err(|e| format!("keyframe {id}: invalid coordinate im = \"{im}\": {e}"))?;
        if let Some(name) = &k.fractal {
            fractal = FractalKind::from_name(name)
                .ok_or_else(|| format!("keyframe {id}: unknown fractal \"{name}\""))?;
        }
        // A custom formula: its text (or new parameters or a slice for the one in force), compiled once.
        if k.formula_slice.is_some() && sf.format_version.unwrap_or(SCRIPT_FORMAT_MIN) < SLICE_FORMAT {
            return Err(format!("keyframe {id}: `formula_slice` needs format_version = {SLICE_FORMAT}"));
        }
        if k.formula.is_some() || k.formula_params.is_some() || k.formula_slice.is_some() {
            if k.fractal.is_some() && fractal != FractalKind::Custom {
                return Err(format!(
                    "keyframe {id}: `formula` is a custom formula, but fractal = \"{}\"; \
                     write fractal = \"Custom\" or leave `fractal` out",
                    fractal.name()
                ));
            }
            let source = match (&k.formula, &custom) {
                (Some(src), _) => src.clone(),
                (None, Some(c)) => c.source.clone(),
                (None, None) => {
                    let key = if k.formula_params.is_some() { "formula_params` with no `formula` to apply them to" } else { "formula_slice` with no `formula` to slice" };
                    return Err(format!("keyframe {id}: `{key}"));
                }
            };
            let params: Vec<(f64, f64)> = match &k.formula_params {
                Some(ps) => ps.iter().map(|[re, im]| (*re, *im)).collect(),
                // New text without parameters: its sliders' defaults, else 0 (`custom_formula::filled`).
                None if k.formula.is_some() => Vec::new(),
                None => custom.as_ref().map(|c| c.params.clone()).unwrap_or_default(),
            };
            if params.len() > fractadyne_core::ir::parse::MAX_PARAMS {
                return Err(format!(
                    "keyframe {id}: {} formula parameters; a formula has at most {}",
                    params.len(),
                    fractadyne_core::ir::parse::MAX_PARAMS
                ));
            }
            if params.iter().any(|(re, im)| !(re.is_finite() && im.is_finite())) {
                return Err(format!("keyframe {id}: a formula parameter is not a finite number"));
            }
            let slice = match &k.formula_slice {
                Some(text) => crate::formula_slice::Slice::from_text(text).map_err(|e| format!("keyframe {id}: {e}"))?,
                None if k.formula.is_some() => None,
                None => custom.as_ref().and_then(|c| c.slice.clone()),
            };
            let tilts = |s: &Option<crate::formula_slice::Slice>| s.as_ref().map(|s| s.axis);
            // One compile for each text: a new value only changes what the module is given, so a tour
            // that sweeps a parameter no longer compiles one module for every keyframe. (They took
            // ~10 ms each: the slices video's 1098 held the UI thread for 10-13 s.)
            // (And one for each thing it tilts: a new slope or anchor is only values too.)
            let c = match compiled.iter().find(|c| c.source == source && tilts(&c.slice) == tilts(&slice)).cloned() {
                Some(c) if c.params == crate::custom_formula::filled(&source, &params) && c.slice == slice => c,
                Some(c) => std::sync::Arc::new(
                    c.with_params(&params)
                        .and_then(|c| c.with_slice(slice))
                        .map_err(|e| format!("keyframe {id}: the formula's parameters do not fit: {e}"))?,
                ),
                None => {
                    let c = std::sync::Arc::new(
                        crate::custom_formula::CustomFormula::compile_sliced(&source, &params, slice)
                            .map_err(|e| format!("keyframe {id}: the formula does not compile: {e}"))?,
                    );
                    compiled.push(c.clone());
                    // A finished compile is work, and a tour may hold many formulas: without this the
                    // watchdog logged "possible hang" over the compiles of a tour that was fine. One
                    // that never returns still lets the stall clock run out.
                    crate::diag::alive();
                    c
                }
            };
            custom = Some(c);
            fractal = FractalKind::Custom;
        }
        if fractal == FractalKind::Custom && custom.is_none() {
            return Err(format!(
                "keyframe {id}: fractal = \"Custom\" needs a `formula` — the step, as the Custom \
                 formula dialog takes it"
            ));
        }
        // 1× (4 units tall) frames every escape-time family whole, so less is never wanted there.
        // An L-system's world is turtle steps — the dragon is ~1 across, a plant 100s — and its
        // framing shot can need any zoom.
        let logmag = if fractal == FractalKind::LSystem { zoom_log10 } else { zoom_log10.max(0.0) } * std::f64::consts::LN_10;
        if fractal == FractalKind::LSystem && (center.is_none() || zoom.is_none()) {
            return Err(format!(
                "keyframe {id}: an L-system keyframe needs `re`, `im` and `zoom` (here or inherited) — \
                 an L-system's coordinates are its own; Tools ▸ Tour from current view writes them"
            ));
        }
        // An L-system: its system, order, angle and drawing (inherited forward).
        if let Some(text) = &k.lsystem {
            let system = match fractadyne_core::lsystem::library::find(text) {
                Some(e) => e.system(),
                None => fractadyne_core::lsystem::LSystem::parse(text),
            }
            .map_err(|e| format!("keyframe {id}: `lsystem` is neither a library name nor a system that reads: {e}"))?;
            ls.system = Some(std::sync::Arc::new(system));
        }
        match &k.order {
            Some(NumOrStr::Str(s)) if s.eq_ignore_ascii_case("auto") => ls.order = None,
            Some(NumOrStr::Num(n)) if n.fract() == 0.0 && (0.0..=f64::from(fractadyne_core::lsystem::MAX_ORDER)).contains(n) => {
                ls.order = Some(*n as u32)
            }
            Some(o) => {
                return Err(format!(
                    "keyframe {id}: order = {} — a whole number up to {}, or \"auto\" (it follows the zoom)",
                    o.as_string(),
                    fractadyne_core::lsystem::MAX_ORDER
                ))
            }
            None => {}
        }
        if let Some(a) = k.angle {
            if !(a.is_finite() && a.abs() <= 360.0) {
                return Err(format!("keyframe {id}: angle = {a} — degrees, −360 to 360"));
            }
            ls.angle = Some(a);
        }
        if let Some(d) = k.draw {
            if !d.is_finite() {
                return Err(format!("keyframe {id}: draw = {d} — how much is drawn, 0 to 1"));
            }
            ls.draw = Some(d.clamp(0.0, 1.0) as f32);
        }
        for (key, value, slot) in [("trap_phase", k.trap_phase, &mut phases.trap), ("interior_trap_phase", k.interior_trap_phase, &mut phases.inside)] {
            if let Some(d) = value {
                if !(d.is_finite() && d.abs() <= TRAP_PHASE_MAX) {
                    return Err(format!("keyframe {id}: {key} = {d} — degrees, unwrapped, up to a thousand turns (±{TRAP_PHASE_MAX})"));
                }
                *slot = Some(d);
            }
        }
        if let Some(d) = k.rotate {
            if !(d.is_finite() && d.abs() <= ROTATE_MAX) {
                return Err(format!("keyframe {id}: rotate = {d} — degrees, unwrapped, up to a thousand turns (±{ROTATE_MAX})"));
            }
            rotate = d;
        }
        if let Some(o) = k.palette_offset {
            if sf.format_version.unwrap_or(SCRIPT_FORMAT_MIN) < KEYFRAME_COLORING_FORMAT {
                return Err(format!(
                    "keyframe {id}: `palette_offset` needs format_version = {KEYFRAME_COLORING_FORMAT}"
                ));
            }
            if !(o.is_finite() && o.abs() <= PALETTE_OFFSET_MAX) {
                return Err(format!("keyframe {id}: palette_offset = {o} — palette cycles, unwrapped, up to a thousand either way (±{PALETTE_OFFSET_MAX})"));
            }
            palette_offset = Some(o);
        }
        // The coloring from here on (format 6), checked as `[render.coloring]` is: each key it
        // names replaces the one before, the rest inherited.
        if let Some(t) = &k.coloring {
            let version = sf.format_version.unwrap_or(SCRIPT_FORMAT_MIN);
            if version < KEYFRAME_COLORING_FORMAT {
                return Err(format!(
                    "keyframe {id}: `coloring` needs format_version = {KEYFRAME_COLORING_FORMAT}"
                ));
            }
            let mut list: Vec<(String, String)> = coloring.as_deref().cloned().unwrap_or_default();
            for (key, value) in
                resolve_coloring_in(Some(t), version, &format!("keyframe {id}: coloring"))?
            {
                list.retain(|(k, _)| *k != key);
                list.push((key, value));
            }
            coloring = Some(std::sync::Arc::new(list));
        }
        // The masses from here on (format 7): the list stated, or the ones in force under a new
        // falloff or momentum (format 8) or motion time (format 9), or a preset's (format 9); `[]`
        // for none. Only on a family that takes them.
        if k.masses.is_some()
            || k.masses_falloff.is_some()
            || k.masses_momentum.is_some()
            || k.masses_time.is_some()
            || k.masses_preset.is_some()
        {
            let version = sf.format_version.unwrap_or(SCRIPT_FORMAT_MIN);
            if version < MASSES_FORMAT {
                let key = if k.masses.is_some() {
                    "masses"
                } else if k.masses_falloff.is_some() {
                    "masses_falloff"
                } else if k.masses_momentum.is_some() {
                    "masses_momentum"
                } else if k.masses_time.is_some() {
                    "masses_time"
                } else {
                    "masses_preset"
                };
                return Err(format!(
                    "keyframe {id}: `{key}` needs format_version = {MASSES_FORMAT}"
                ));
            }
            if k.masses_momentum.is_some() && version < MOMENTUM_FORMAT {
                return Err(format!(
                    "keyframe {id}: `masses_momentum` needs format_version = {MOMENTUM_FORMAT}"
                ));
            }
            let moving_list = k
                .masses
                .as_ref()
                .is_some_and(|l| l.iter().any(|v| v.len() > 5));
            if version < MOTION_FORMAT
                && (k.masses_time.is_some() || k.masses_preset.is_some() || moving_list)
            {
                let key = if k.masses_time.is_some() {
                    "masses_time"
                } else if k.masses_preset.is_some() {
                    "masses_preset"
                } else {
                    "a mass's VX, VY and PIN"
                };
                return Err(format!(
                    "keyframe {id}: {key} needs format_version = {MOTION_FORMAT}"
                ));
            }
            if k.masses_preset.is_some() && (k.masses.is_some() || k.masses_falloff.is_some()) {
                return Err(format!(
                    "keyframe {id}: masses_preset sets the masses and their falloff: give it without masses and masses_falloff"
                ));
            }
            let t = match k.masses_time {
                Some(t) if (0.0..=fractadyne_core::masses::motion::T_MAX).contains(&t) => t,
                Some(t) => {
                    return Err(format!(
                        "keyframe {id}: masses_time = {t} — from 0 to {}",
                        fractadyne_core::masses::motion::T_MAX
                    ))
                }
                None => masses.as_ref().map_or(0.0, |m| m.motion().t),
            };
            let preset = match k.masses_preset.as_deref() {
                None => None,
                Some(name) => Some(
                    fractadyne_core::masses::motion::Preset::from_key(name).ok_or_else(|| {
                        let names: Vec<&str> = fractadyne_core::masses::motion::Preset::ALL
                            .iter()
                            .map(|p| p.key())
                            .collect();
                        format!(
                            "keyframe {id}: masses_preset = \"{name}\" — one of {}",
                            names.join(", ")
                        )
                    })?,
                ),
            };
            let momentum = match k.masses_momentum {
                Some(m) if (0.0..=fractadyne_core::masses::MOMENTUM_MAX).contains(&m) => m,
                Some(m) => {
                    return Err(format!(
                        "keyframe {id}: masses_momentum = {m} — from 0 to {}",
                        fractadyne_core::masses::MOMENTUM_MAX
                    ))
                }
                None => masses.as_ref().map_or(0.0, |m| m.momentum()),
            };
            let falloff = match (preset, k.masses_falloff) {
                (Some(p), _) => p.setup().falloff,
                (None, Some(p)) => {
                    fractadyne_core::masses::Falloff::from_power(p).ok_or_else(|| {
                        format!("keyframe {id}: masses_falloff = {p} — 1 for 1/r, 2 for 1/r²")
                    })?
                }
                (None, None) => masses.as_ref().map(|m| m.falloff).unwrap_or_default(),
            };
            let list: Vec<Vec<f64>> = match (preset, &k.masses) {
                (Some(p), _) => tour_mass_numbers(&p.setup()),
                (None, Some(l)) => l.clone(),
                (None, None) => masses.as_ref().map(tour_mass_numbers).unwrap_or_default(),
            };
            masses = tour_masses(&id, &list, falloff, momentum, t)?;
        }
        // The mirrors and lenses from here on (format 11): the list stated, or the ones in force under
        // a new softness; `[]` for none. They ride on the masses (`with_elements`).
        if k.elements.is_some() || k.elements_softness.is_some() {
            if sf.format_version.unwrap_or(SCRIPT_FORMAT_MIN) < OPTICS_FORMAT {
                let key = if k.elements.is_some() {
                    "elements"
                } else {
                    "elements_softness"
                };
                return Err(format!(
                    "keyframe {id}: `{key}` needs format_version = {OPTICS_FORMAT}"
                ));
            }
            let soft = match k.elements_softness {
                Some(s) if (0.0..=fractadyne_core::optics::SOFTNESS_MAX).contains(&s) => s,
                Some(s) => {
                    return Err(format!(
                        "keyframe {id}: elements_softness = {s} — from 0 (hard edges) to {}",
                        fractadyne_core::optics::SOFTNESS_MAX
                    ))
                }
                None => optics.softness(),
            };
            let list = match &k.elements {
                Some(l) => tour_elements(&id, l)?,
                None => optics.list().to_vec(),
            };
            optics = fractadyne_core::optics::Optics::new(list, soft);
        }
        masses = crate::masses_text::with_elements(masses, &optics);
        if masses.is_some() && !fractal.takes_masses() {
            let (what, key) = if masses.as_ref().is_some_and(|m| m.list().is_empty()) {
                ("mirrors and lenses", "elements")
            } else {
                ("masses", "masses")
            };
            return Err(format!(
                "keyframe {id}: {what} apply to the Mandelbrot set, the Multibrot sets and Burning Ship \
                 (and their Julia sets), not {}; write {key} = [] before changing to it",
                fractal.name()
            ));
        }
        if let Some(j) = k.julia {
            julia = j;
        }
        if let Some(d) = k.dual {
            dual = d;
        }
        if let Some(s) = k.dual_split {
            // Same bounds the divider drag enforces (`ui/central.rs`): neither panel may collapse.
            dual_split = Some(s.clamp(crate::DUAL_SPLIT_MIN, crate::DUAL_SPLIT_MAX));
        }
        if let (Some(r), Some(i)) = (k.julia_re, k.julia_im) {
            julia_c = Some((r, i));
        }
        if let Some(o) = k.orbits {
            orbits = o;
        }
        if let Some(m) = k.minimap {
            minimap = m;
        }
        if let Some(m) = k.mass_markers {
            if sf.format_version.unwrap_or(SCRIPT_FORMAT_MIN) < MOTION_FORMAT {
                return Err(format!(
                    "keyframe {id}: `mass_markers` needs format_version = {MOTION_FORMAT}"
                ));
            }
            mass_markers = m;
        }
        if let Some(g) = k.mass_grid {
            if sf.format_version.unwrap_or(SCRIPT_FORMAT_MIN) < MOTION_FORMAT {
                return Err(format!(
                    "keyframe {id}: `mass_grid` needs format_version = {MOTION_FORMAT}"
                ));
            }
            let most = crate::mass_motion::GRID_STRENGTH_MAX;
            if !(0.0..=most).contains(&g) {
                return Err(format!("keyframe {id}: mass_grid = {g} — from 0 to {most}"));
            }
            mass_grid = g;
        }
        let framing_version = sf.format_version.unwrap_or(SCRIPT_FORMAT_MIN);
        let julia_view =
            tour_julia_view(&id, k, &mut julia_view_text, center_prec, framing_version)?;
        tour_trails(&id, k, &mut trails_on, &mut trail_look, framing_version)?;
        if let (Some(r), Some(i)) = (k.orbit_re, k.orbit_im) {
            orbit = Some((r, i));
        }
        let version = sf.format_version.unwrap_or(SCRIPT_FORMAT_MIN);
        orbit_look = tour_orbit_look(&id, k, orbit_look, version)?;
        if let Some(m) = k.max_iter {
            max_iter = Some(m.max(1));
        }
        if let Some(spec) = &k.palette {
            palette = Some(match pal_ids.get(spec) {
                Some(i) => *i,
                None => {
                    // Not a [[palette]] id — a built-in preset named (or indexed) inline.
                    let idx = preset_index(spec)
                        .ok_or_else(|| format!("keyframe {id}: unknown palette \"{spec}\""))?;
                    *pal_ids.entry(spec.clone()).or_insert_with(|| {
                        palettes.push(TourPalette::Preset(idx));
                        palettes.len() - 1
                    })
                }
            });
        }
        kfs.push(Kf {
            id: id.clone(),
            at,
            hold,
            transition: TransitionKind::parse(k.transition.as_deref()),
            // Clamped to the hold it lives inside: a transition still ramping when the next
            // keyframe arrives would hand over at partial brightness, which reads as a glitch.
            // ⚠Clamped to EXACTLY `hold`, with no epsilon — an earlier version added 0.0001 "for
            // safety" and the ramp then peaked at 0.9998 instead of 1.0, i.e. the picture jumped
            // the last 0.02% at the handover. A transition therefore needs a hold to live in; on a
            // keyframe with `hold = 0` there is no room and it does nothing. 0.6 s is a
            // conventional dissolve length.
            transition_secs: k.transition_secs.unwrap_or(0.6).clamp(0.0, hold.max(0.0)),
            fade_out_secs: k.fade_out_secs.unwrap_or(0.0).clamp(0.0, hold.max(0.0)),
            ease: EaseKind::parse(k.ease.as_deref()),
            cx,
            cy,
            logmag,
            fractal,
            custom: custom.clone(),
            julia,
            dual,
            dual_split,
            julia_c,
            orbits,
            minimap,
            mass_markers,
            mass_grid,
            orbit,
            orbit_look,
            max_iter,
            palette,
            ls: ls.clone(),
            phases,
            rotate,
            palette_offset,
            coloring: coloring.clone(),
            masses: masses.clone(),
            julia_view,
            mass_trails: trails_on.then_some(trail_look),
        });
    }
    let total = kfs.last().map(|k| k.at + k.hold).unwrap_or(0.0);
    // Annotation anchors are viewed at whatever depth the camera reaches, so parse them at the
    // deepest keyframe's precision — a callout on a 1e94× dendrite is useless at 64 bits.
    let anchor_prec = center_prec;

    // --- annotations (one array, tagged by kind) ---
    let (mut captions, mut callouts, mut spotlights) = (Vec::new(), Vec::new(), Vec::new());
    for (i, a) in sf.annotation.iter().enumerate() {
        let id = a.id.clone().unwrap_or_else(|| format!("#{}", i + 1));
        let start = a.t.max(0.0);
        let end = if a.secs > 0.0 { start + a.secs } else { total.max(start) };
        let fade = a.fade.unwrap_or(0.4).max(0.0);
        let kind = a.kind.trim().to_ascii_lowercase();
        // Anchor coordinate, for the kinds that have one.
        let anchor = || -> Result<(fractadyne_core::BigFloat, fractadyne_core::BigFloat), String> {
            let (re, im) = match (&a.location, &a.re, &a.im) {
                (Some(name), _, _) => {
                    let l = locs
                        .get(name.as_str())
                        .ok_or_else(|| format!("{kind} {id}: unknown location \"{name}\""))?;
                    (l.re.clone(), l.im.clone())
                }
                (None, Some(re), Some(im)) => (re.clone(), im.clone()),
                _ => {
                    return Err(format!(
                        "{kind} {id}: needs an anchor — either location = \"id\" or both re and im"
                    ))
                }
            };
            let cx = fractadyne_core::parse_real_expr(&re, anchor_prec)
                .map_err(|e| format!("{kind} {id}: invalid coordinate re = \"{re}\": {e}"))?;
            let cy = fractadyne_core::parse_real_expr(&im, anchor_prec)
                .map_err(|e| format!("{kind} {id}: invalid coordinate im = \"{im}\": {e}"))?;
            Ok((cx, cy))
        };
        let text = || -> Result<String, String> {
            a.text
                .clone()
                .filter(|t| !t.is_empty())
                .ok_or_else(|| format!("{kind} {id}: `text` is required"))
        };
        match kind.as_str() {
            "caption" => captions.push(Caption {
                text: text()?,
                start,
                end,
                fade,
                pos: match a.pos.as_deref().map(|s| s.to_ascii_lowercase()).as_deref() {
                    Some("top") => CaptionPos::Top,
                    Some("center" | "centre" | "middle") => CaptionPos::Center,
                    _ => CaptionPos::Bottom,
                },
                size: a.size.unwrap_or(22.0).clamp(8.0, 96.0) as f32,
            }),
            "callout" => {
                let (cx, cy) = anchor()?;
                callouts.push(Callout {
                    text: text()?,
                    cx,
                    cy,
                    start,
                    end,
                    fade,
                    size: a.size.unwrap_or(18.0).clamp(8.0, 96.0) as f32,
                });
            }
            "spotlight" => {
                let (cx, cy) = anchor()?;
                spotlights.push(Spotlight {
                    cx,
                    cy,
                    radius: a.radius.unwrap_or(0.25).clamp(0.02, 2.0) as f32,
                    soft: a.softness.unwrap_or(0.08).clamp(0.0, 1.0) as f32,
                    dim: a.dim.unwrap_or(0.7).clamp(0.0, 1.0) as f32,
                    start,
                    end,
                    fade,
                });
            }
            other => {
                return Err(format!(
                    "annotation {id}: unknown kind \"{other}\" (expected caption, callout, or spotlight)"
                ))
            }
        }
    }

    // --- chapters: each runs to the start of the next ---
    let mut segments: Vec<Segment> = sf
        .segment
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let id = s
                .id
                .clone()
                .or_else(|| s.title.clone())
                .unwrap_or_else(|| format!("{}", i + 1));
            Segment {
                title: s.title.clone().unwrap_or_else(|| id.clone()),
                id,
                start: s.t.max(0.0),
                end: total,
            }
        })
        .collect();
    segments.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    for i in 0..segments.len().saturating_sub(1) {
        segments[i].end = segments[i + 1].start;
    }

    Ok(Playback {
        name: if sf.name.is_empty() { "Script".to_string() } else { sf.name },
        source: None, // set by the loaders below; a synthesized tour has no file
        kfs,
        values_glide: sf.format_version.unwrap_or(SCRIPT_FORMAT_MIN) >= VALUES_GLIDE_FORMAT,
        total,
        started: false,
        loop_: sf.loop_,
        bench,
        captions,
        callouts,
        spotlights,
        palettes,
        segments,
        speed: 1.0,
        paused: false,
        finished: false,
        render: resolve_render(&sf.render, sf.format_version.unwrap_or(SCRIPT_FORMAT_MIN))?,
        paced_hold: 0.0,
        pace: Pace::parse(sf.playback.pace.as_deref())?,
        settle_timeout: sf.playback.settle_timeout.unwrap_or(20.0).max(0.0),
        settle_waited: 0.0,
        settle_kf: usize::MAX,
        pace_waited: 0.0,
        pace_released: false,
        hold_ref_waited: 0.0,
        cur_t: 0.0,
        last_now: None,
        wall_t: 0.0,
    })
}

/// Resolve the `[render]` table (size string, mp4 spec) into the form the renderer merges with
/// the CLI flags. `version`: the script's `format_version`.
fn resolve_render(r: &RenderFile, version: u32) -> Result<TourRender, String> {
    let (width, height) = match &r.size {
        Some(s) => {
            let (w, h) = crate::parse_size(s);
            // Both halves, not just the width: "1920x108O" parses the width and silently drops
            // the height, so the tour renders at an aspect nobody authored. Same rule the CLI
            // applies in `arg_size`.
            if w.is_none() || (h.is_none() && crate::size_has_separator(s)) {
                return Err(format!("[render] size = \"{s}\": expected WIDTHxHEIGHT or a width"));
            }
            (w, h)
        }
        None => (None, None),
    };
    Ok(TourRender {
        width,
        height,
        fps: r.fps.filter(|f| *f > 0.0),
        ss: r.ss.map(|s| s.clamp(1, 8)),
        prefix: r.prefix.clone(),
        out: r.out.as_ref().map(std::path::PathBuf::from),
        mp4: match &r.mp4 {
            None | Some(Mp4Spec::Flag(false)) => None,
            Some(Mp4Spec::Flag(true)) => Some(None),
            Some(Mp4Spec::Path(p)) => Some(Some(std::path::PathBuf::from(p))),
        },
        max_iter: r.max_iter,
        auto_iter: r.auto_iter,
        show_location: r.show_location.unwrap_or(false),
        normalize: r.normalize.unwrap_or(false),
        coloring: resolve_coloring(r.coloring.as_ref(), version)?,
    })
}

/// `[render.coloring]` checked against the field table (`coloring_fields`): a key it does not
/// have, a value of the wrong shape, one it cannot read or one out of range is an error naming the
/// key, so a misspelled coloring stops the tour instead of rendering in the viewer's. A script of
/// format 2 states `light_angle` in radians; its value is kept in degrees, as format 3 states it.
fn resolve_coloring(t: Option<&toml::Table>, version: u32) -> Result<Vec<(String, String)>, String> {
    resolve_coloring_in(t, version, "[render.coloring]")
}

/// [`resolve_coloring`] for a table an error calls `what` (a keyframe's `coloring`, format 6).
fn resolve_coloring_in(
    t: Option<&toml::Table>,
    version: u32,
    what: &str,
) -> Result<Vec<(String, String)>, String> {
    let Some(t) = t else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for (k, v) in t {
        let Some(f) = crate::coloring_fields::FIELDS.iter().find(|f| f.key == k.as_str()) else {
            return Err(format!(
                "{what} has no key `{k}`; its keys are {}",
                crate::coloring_fields::KEYS.join(", ")
            ));
        };
        let bad = || format!("{what} {k} = {v}: expected {}", f.tour_type());
        let mut text = crate::coloring_fields::toml_text(v).ok_or_else(bad)?;
        if version < 3 && k == "light_angle" {
            let rad = text.trim().parse::<f32>().map_err(|_| bad())?;
            text = format!("{}", rad.to_degrees().rem_euclid(360.0));
        }
        let mut scratch = fractadyne_state::ColoringSpec::default();
        let mut clamped = Vec::new();
        if crate::coloring_fields::read_key(&mut scratch, k, &text, &mut clamped) != Some(true) || !clamped.is_empty() {
            return Err(bad());
        }
        out.push((k.clone(), text));
    }
    Ok(out)
}

/// Built-in benchmark tour: a steady zoom into a Seahorse-Valley spiral over a fixed
/// timeline, so successive builds / machines render the same work.
fn benchmark_playback() -> Playback {
    let cx = crate::known_points::SEAHORSE_RE_36;
    let cy = crate::known_points::SEAHORSE_IM;
    let zooms = ["1", "1e3", "1e6", "1e9", "1e12"];
    let keyframe = zooms
        .iter()
        .enumerate()
        .map(|(i, z)| KeyframeFile {
            t: Some(i as f64 * 4.0), // one 4-second glide per decade-triple
            re: Some(cx.to_string()),
            im: Some(cy.to_string()),
            zoom: Some(NumOrStr::Str(z.to_string())),
            fractal: Some("Mandelbrot".to_string()),
            julia: Some(false),
            ..Default::default()
        })
        .collect();
    let sf = ScriptFile {
        name: "Built-in benchmark".to_string(),
        loop_: false,
        keyframe,
        ..Default::default()
    };
    resolve_script(sf, Some(Bench::new())).expect("valid benchmark script")
}

impl FractadyneApp {
    /// Start the built-in benchmark tour.
    pub(crate) fn start_benchmark(&mut self) {
        self.dual = false; // benchmark measures the single-view pipeline
        self.playback = Some(benchmark_playback());
    }

    /// Apply a frame's scripted coloring. A preset is selected outright (so a static tour colors
    /// exactly as picking that preset would); a keyframe-to-keyframe morph installs blended stops
    /// as the custom palette. Either way binary/duotone are cleared, so a deep exterior-only view
    /// renders as a gradient rather than one flat color.
    pub(crate) fn apply_script_palette(&mut self, pal: &PaletteApply) {
        match pal {
            PaletteApply::Preset(i) => {
                self.coloring.palette_idx = (*i).min(fractadyne_color::PRESETS.len() - 1);
                self.coloring.use_custom_palette = false;
            }
            PaletteApply::Stops(stops) => {
                self.coloring.custom_palette = stops.clone();
                // ⚠Clear the segments, as every path that sets stops must (`custom_segments`):
                // since P1 a viewer's custom gradient has them, they win over the stops, and a tour
                // drew the viewer's own gradient instead of its morph. They come back with the
                // rest of the viewer's coloring when the tour ends (`PlaybackRestore::coloring`).
                self.coloring.custom_segments.clear();
                self.coloring.custom_palette_flat = false;
                self.coloring.use_custom_palette = true;
            }
        }
        self.coloring.use_binary = false;
        self.coloring.use_duotone = false;
    }

    /// Is a tour actually RUNNING — as opposed to merely loaded? A finished tour keeps its player
    /// on screen parked at the final keyframe, and for everything that asks "is the camera being
    /// driven?" that state is an idle view, not playback: it may settle its AA, arm frame-cost
    /// measurements, and use the progressive cold start, exactly as if a user had stopped there.
    /// Callers that mean "is a tour loaded at all?" (its annotations, Esc, the Stop menu item) keep
    /// testing `playback.is_some()`.
    pub(crate) fn tour_playing(&self) -> bool {
        self.playback.as_ref().is_some_and(|p| !p.finished)
    }

    /// The masses' markers (`mass_markers`), the distortion grid (`mass_grid`) and the trails (`mass_trails`)
    /// on a tour frame's pane showing `vp`, for the masses where they are at the frame's time: on the families that take
    /// masses, as deep as the window shows them.
    fn stamp_tour_masses(
        &self,
        (markers, grid, trails): (bool, f64, Option<crate::mass_motion::TrailLook>),
        px: &mut [f32],
        w: u32,
        h: u32,
        vp: &fractadyne_core::Viewport,
    ) {
        if !(markers || grid > 0.0 || trails.is_some())
            || !self.fractal.takes_masses()
            || vp.log2_magnification() >= crate::ui::masses_panel::MARKER_LOG2_MAG_MAX
        {
            return;
        }
        let Some(m) = self.masses_moved() else {
            return;
        };
        crate::mass_markers::stamp_mass_grid(px, w, h, vp, &m, grid);
        // The trails over the grid and under the markers, as the window draws them (design/masses.md §21).
        if let Some(look) = trails {
            if let Some(trail) = self.mass_trail() {
                let pal = self.trail_lut(look.colors);
                crate::mass_markers::stamp_mass_trails(
                    px,
                    w,
                    h,
                    vp,
                    &trail,
                    m.list().len(),
                    &look,
                    pal.as_ref(),
                );
            }
        }
        if markers {
            // The mirrors and lenses under the masses (design/optics.md step 6), as the live window has them.
            crate::mass_markers::stamp_element_markers(px, w, h, vp, m.optics());
            crate::mass_markers::stamp_mass_markers(px, w, h, vp, &m);
        }
    }

    /// Start playing `pb` live: keep the viewer's own iteration budget, coloring and overlays to
    /// hand back when it ends (`stop_playback`) — a script's settings are the script's, not a
    /// permanent change to the session — and put on the tour's `[render.coloring]`.
    pub(crate) fn begin_playback(&mut self, pb: Playback) {
        self.playback_restore = Some(PlaybackRestore {
            max_iter: self.render_cfg.max_iter,
            auto_iter: self.render_cfg.auto_iter,
            coloring: self.coloring_spec(),
            minimap: self.dialogs.minimap,
            show_orbits: self.anim.show_orbits,
            dual_split: self.dual_split,
        });
        self.apply_tour_coloring(&pb.render);
        self.playback = Some(pb);
    }

    /// Put on a tour's `[render.coloring]` (checked when the script was read): each key it names
    /// replaces the setting, the rest stay as they are.
    pub(crate) fn apply_tour_coloring(&mut self, render: &TourRender) {
        if !render.coloring.is_empty() {
            let mut spec = self.coloring_spec();
            for (k, v) in &render.coloring {
                crate::coloring_fields::read_key(&mut spec, k, v, &mut Vec::new());
            }
            self.apply_coloring_spec(&spec);
        }
        // What a keyframe's coloring starts from (format 6, `apply_sampled_settings`).
        self.tour_coloring_base = Some(self.coloring_spec());
    }

    /// Stop the active tour and hand the viewer their own iteration budget and coloring back.
    /// Every path that ends playback goes through here — Esc, Tools → Stop playback, autopilot,
    /// and the tour running out — or a script's settings would silently become the session's.
    pub(crate) fn stop_playback(&mut self) {
        self.playback = None;
        self.tour_coloring_base = None;
        // A tour's queued lookahead builds are for depths ALONG THE TOUR; nothing pumps them once
        // it stops (and the interactive pump must not inherit them), so drop them here rather
        // than hold finished orbits resident until the next `invalidate_refs`.
        self.ref_prefetch.clear();
        self.hold_prefetch.clear();
        if let Some(r) = self.playback_restore.take() {
            self.render_cfg.max_iter = r.max_iter;
            self.render_cfg.auto_iter = r.auto_iter;
            self.apply_coloring_spec(&r.coloring);
            self.dialogs.minimap = r.minimap;
            self.anim.show_orbits = r.show_orbits;
            self.dual_split = r.dual_split;
        }
    }

    /// Apply the per-frame render settings a script states (iteration budget, palette). The
    /// budget is EXACT — a keyframe that asks for 8M iterations at 1e94× means 8M, not 8M scaled
    /// again by depth. Settings the script leaves unset are left alone.
    /// The effective `(max_iter, auto_iter)` a sampled tour frame renders with — the tour loop's
    /// "reset to base, then let the keyframe override" rule, in ONE place.
    ///
    /// ⭐It is a function rather than two inline lines because the PREFETCH has to price the
    /// successor's reference exactly as the successor itself will be priced. When those two
    /// disagree the prefetched reference fails `precomputed_matches` and is silently rebuilt on the
    /// main thread — which is precisely what happened while the prefetch read `render_cfg` (still
    /// holding the CURRENT frame's per-keyframe count) instead of sampling the successor.
    pub(crate) fn sampled_iter_budget(
        s: &Sampled,
        base_iter: u32,
        base_auto: bool,
    ) -> crate::render::IterBudget {
        match s.max_iter {
            // Mirrors `apply_sampled_settings`: an explicit per-keyframe count also pins auto off.
            Some(m) => crate::render::IterBudget { max_iter: m, auto_iter: false },
            None => crate::render::IterBudget { max_iter: base_iter, auto_iter: base_auto },
        }
    }

    /// Set the app up for a tour frame's sample `s` as the frame loop does, and return its
    /// iteration budget: its formula, fractal, Julia state, iteration budget and keyframe settings.
    /// (One function so the self-test rebuilds a tour's frame exactly as the loop rendered it.)
    pub(crate) fn enter_tour_frame(&mut self, s: &Sampled, base_iter: u32, base_auto: bool) -> crate::render::IterBudget {
        self.install_tour_formula(s);
        self.install_tour_masses(s);
        self.fractal = s.fractal;
        self.julia_mode = s.julia && s.fractal.supports_julia();
        // (A family with no Julia set has no dual view, whatever an earlier keyframe said.)
        self.dual = s.dual && s.fractal.supports_julia();
        if let Some(c) = s.julia_c {
            self.julia_c = c;
        }
        if s.fractal == FractalKind::LSystem {
            self.apply_tour_lsystem(&s.ls);
        }
        // Per-keyframe iteration budget + palette; fall back to the script-wide base. This is
        // what lets one script hold a 1.33× home view at a few thousand iterations and a 1e94×
        // spar at millions — a single budget either starves the deep frames or makes the
        // shallow ones cost minutes each.
        // Behavior-identical to the old `= base_iter; = base_auto;` pair (the
        // `apply_sampled_settings` below re-applies the same override), but routed through the
        // helper so this frame and the prefetch of the NEXT one read the same rule.
        let frame_budget = Self::sampled_iter_budget(s, base_iter, base_auto);
        self.render_cfg.max_iter = frame_budget.max_iter;
        self.render_cfg.auto_iter = frame_budget.auto_iter;
        self.apply_sampled_settings(s);
        frame_budget
    }

    /// The coloring a sampled frame's keyframes name (format 6), as [`Self::apply_sampled_settings`]
    /// puts it on: the table's settings as the tour started (`apply_tour_coloring`), with the keys the
    /// keyframes have named up to this frame on them. `None` when none has, or it is the coloring now.
    fn sampled_coloring_spec(&self, s: &Sampled) -> Option<fractadyne_state::ColoringSpec> {
        let list = s.coloring.as_ref()?;
        let now = self.coloring_spec();
        let mut spec = now.clone();
        if let Some(base) = &self.tour_coloring_base {
            crate::coloring_fields::copy_table_fields(base, &mut spec);
        }
        for (k, v) in list.iter() {
            crate::coloring_fields::read_key(&mut spec, k, v, &mut Vec::new());
        }
        (spec != now).then_some(spec)
    }

    pub(crate) fn apply_sampled_settings(&mut self, s: &Sampled) {
        if let Some(m) = s.max_iter {
            self.render_cfg.max_iter = m;
            self.render_cfg.auto_iter = false;
        }
        // The keyframes' coloring (format 6): the table's settings as the tour started
        // (`apply_tour_coloring`), with the keys the keyframes have named up to this one on them, put
        // on only when that changes something. Not the palette, which `palette` sets below.
        if let Some(spec) = self.sampled_coloring_spec(s) {
            self.apply_coloring_spec(&spec);
        }
        if let Some(p) = &s.palette {
            self.apply_script_palette(p);
        }
        s.phases.apply(&mut self.coloring.trap_place, &mut self.coloring.interior_trap_place);
        if let Some(o) = s.palette_offset {
            self.coloring.offset = palette_offset_wrapped(o);
        }
    }

    /// Load a camera-tour script (TOML) via a file dialog and start playing it.
    /// Menu / picker entry: choose a script file and play it. The picker opens in the last
    /// script's directory when there is one.
    pub(crate) fn load_script(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter(tr!(script_file_filter), &["toml"]);
        // Prefer the last script's own directory; otherwise the shared last-used directory.
        let seed = self
            .last_script
            .as_ref()
            .and_then(|p| p.parent())
            .filter(|d| d.is_dir())
            .map(|d| d.to_path_buf())
            .unwrap_or_else(|| self.dialog_dir_default());
        dialog = dialog.set_directory(seed);
        let Some(path) = crate::diag::modal(|| dialog.pick_file()) else {
            return;
        };
        self.remember_dir(&path);
        self.start_script(path);
    }

    /// Toolbar ▶ entry: replay the last script with one click, falling back to the picker when
    /// there is none or the remembered file has moved. The common case — re-playing the same tour
    /// (during this session's crash hunting it meant a file dialog per attempt) — is now one click.
    pub(crate) fn play_last_or_pick_script(&mut self) {
        match self.last_script.clone() {
            Some(path) if path.is_file() => self.start_script(path),
            _ => self.load_script(),
        }
    }

    /// Load `path`, remember it as the last script (for the toolbar/menu default), and start
    /// playback. A parse error reports through the same panel the picker used.
    pub(crate) fn start_script(&mut self, path: std::path::PathBuf) {
        match read_script(&path).and_then(|sf| resolve_script(sf, None)) {
            Ok(mut pb) => {
                pb.source = Some(path.clone());
                self.last_script = Some(path);
                self.begin_playback(pb);
            }
            Err(e) => {
                self.dialogs.notice = Some((
                    tr!(script_load_failed),
                    format!("{}\n\n{e}", path.display()),
                ));
            }
        }
    }

    /// Draw the active tour captions over the fractal (live playback). Each caption fades in/out
    /// per its timeline window; text is wrapped and centered on its screen anchor over a soft dark
    /// backing so it stays legible on any fractal. (Exported tour frames get the same via a
    /// rasterized overlay — see `render_tour_to_dir`.)
    /// Returns the backing rects of the captions drawn this frame, so callouts can avoid them.
    pub(crate) fn draw_captions(&self, ctx: &egui::Context, rect: egui::Rect) -> Vec<egui::Rect> {
        let Some(pb) = &self.playback else { return Vec::new() };
        if pb.captions.is_empty() {
            return Vec::new();
        }
        let painter =
            crate::ui::central::decor_painter(ctx);
        let mut rects = Vec::new();
        for cap in &pb.captions {
            let a = cap.alpha_at(pb.cur_t);
            if a <= 0.0 {
                continue;
            }
            let color = egui::Color32::from_white_alpha((a * 240.0) as u8);
            let galley = ctx.fonts(|f| {
                f.layout(cap.text.clone(), egui::FontId::proportional(cap.size), color, rect.width() * 0.8)
            });
            let sz = galley.size();
            let x = rect.center().x - sz.x * 0.5;
            let y = match cap.pos {
                CaptionPos::Top => rect.top() + rect.height() * 0.07,
                CaptionPos::Center => rect.center().y - sz.y * 0.5,
                CaptionPos::Bottom => rect.bottom() - rect.height() * 0.09 - sz.y,
            };
            let pos = egui::pos2(x, y);
            let pad = egui::vec2(12.0, 7.0);
            let bg = egui::Rect::from_min_size(pos - pad, sz + pad * 2.0);
            painter.rect_filled(bg, 5.0, egui::Color32::from_black_alpha((a * 130.0) as u8));
            painter.galley(pos, galley, color);
            rects.push(bg);
        }
        rects
    }

    /// Draw the active tour callouts (live playback): a marker ring at each anchored fractal
    /// coordinate — tracking the point as the view moves — plus a labeled leader. Off-screen
    /// anchors are skipped. Exported frames get the same via `stamp_callout`.
    pub(crate) fn draw_callouts(&self, ctx: &egui::Context, rect: egui::Rect, caption_rects: &[egui::Rect]) {
        let Some(pb) = &self.playback else { return };
        if pb.callouts.is_empty() {
            return;
        }
        let ppp = ctx.pixels_per_point() as f64;
        let painter =
            crate::ui::central::decor_painter(ctx);
        let with_a = |c: egui::Color32, a: f32| {
            egui::Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8)
        };
        let pad = egui::vec2(6.0, 4.0);
        // Labels placed so far this frame — new ones avoid overlapping them (several callouts can be
        // on-screen at once, e.g. the intro landmark labels). Seed with the caption rects so labels
        // don't collide with the title/subtitle text either.
        let mut placed: Vec<egui::Rect> = caption_rects.to_vec();
        for co in &pb.callouts {
            let a = co.alpha_at(pb.cur_t);
            if a <= 0.0 {
                continue;
            }
            // The viewport tracks device pixels; convert to egui points, offset by the panel origin.
            let (vpx, vpy) = self.viewport.complex_to_pixel(&co.cx, &co.cy);
            let sp = egui::pos2(rect.min.x + (vpx / ppp) as f32, rect.min.y + (vpy / ppp) as f32);
            if !rect.contains(sp) {
                continue;
            }
            let accent = with_a(crate::theme::BRAND_ACCENT, a);
            painter.circle_stroke(sp, 7.0, egui::Stroke::new(2.0_f32, accent));
            painter.circle_filled(sp, 1.8, accent);
            let galley = ctx.fonts(|f| {
                f.layout_no_wrap(co.text.clone(), egui::FontId::proportional(co.size), with_a(egui::Color32::WHITE, a))
            });
            let gs = galley.size();
            let lp = place_callout_label(sp, gs, rect, 16.0, pad, &mut placed);
            painter.line_segment([sp, lp + gs * 0.5], egui::Stroke::new(1.5_f32, accent));
            let bg = egui::Rect::from_min_size(lp - pad, gs + pad * 2.0);
            painter.rect_filled(bg, 4.0, egui::Color32::from_black_alpha((a * 150.0) as u8));
            painter.galley(lp, galley, with_a(egui::Color32::WHITE, a));
        }
    }

    /// Prepare an interrupted sequence for `--resume`: verify the frames already on disk, discard
    /// any TRAILING ones that are unusable, and confirm the survivors were rendered at this size.
    ///
    /// Necessary because resume's per-frame test is `frame_path.exists()`, and the frame a render
    /// dies on is exactly the one that is present but INCOMPLETE — the disk-full failure at frame
    /// 1091 left a truncated PNG that a naive resume would have kept forever, baking a corrupt
    /// frame into the middle of a 9,931-frame sequence. So the newest frame is checked, and if it
    /// fails, the one before it, and so on until a good one is found: a render can only ever be
    /// killed mid-write on the frame it was writing, so in practice this discards one file.
    ///
    /// Validity here is STRUCTURAL — magic, `IHDR` dimensions, terminating `IEND` — which is
    /// precisely what a truncated or partially-flushed write breaks, and costs a few bytes of IO
    /// per frame instead of a full decode of thousands of 4K images. It would not catch a file
    /// whose pixel data is corrupt but whose framing survived; nothing short of re-rendering
    /// would, and that is not a failure mode an interrupted write produces.
    fn prepare_resume(
        out_dir: &std::path::Path,
        prefix: &str,
        want_w: u32,
        want_h: u32,
    ) -> Result<String, String> {
        let mut idx: Vec<u64> = Vec::new();
        let Ok(rd) = std::fs::read_dir(out_dir) else {
            return Ok(String::new()); // nothing rendered yet
        };
        // `<prefix>_NNNNN.png.part` files are writes that never finished (a frame is renamed into
        // place only once complete — `fractadyne_export::write_png`). They are never frames; remove
        // them so a killed render's leftovers do not pile up across restarts.
        let mut partials = 0usize;
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(rest) = name.strip_prefix(&format!("{prefix}_")) {
                if let Some(num) = rest.strip_suffix(".png.part") {
                    if num.parse::<u64>().is_ok() && std::fs::remove_file(e.path()).is_ok() {
                        partials += 1;
                    }
                } else if let Some(num) = rest.strip_suffix(".png") {
                    if let Ok(n) = num.parse::<u64>() {
                        idx.push(n);
                    }
                }
            }
        }
        let partial_note = match partials {
            0 => String::new(),
            n => format!(", removed {n} unfinished write{}", if n == 1 { "" } else { "s" }),
        };
        if idx.is_empty() {
            return Ok(if partials > 0 {
                format!("Resuming: no frames on disk{partial_note}")
            } else {
                String::new()
            });
        }
        idx.sort_unstable();
        let mut discarded = 0usize;
        while let Some(&top) = idx.last() {
            let path = out_dir.join(format!("{prefix}_{top:05}.png"));
            match png_frame_size(&path) {
                Some((w, h)) if w == want_w && h == want_h => {
                    return Ok(format!(
                        "Resuming: {} frames on disk (through {top}){}{partial_note}",
                        idx.len(),
                        if discarded > 0 {
                            format!(", discarded {discarded} incomplete")
                        } else {
                            String::new()
                        }
                    ));
                }
                // A COMPLETE frame at the wrong size means the folder holds a different render.
                // Resuming would interleave two resolutions into one sequence, so refuse and say
                // so rather than silently producing an unusable mix.
                Some((w, h)) => {
                    return Err(format!(
                        "{} holds {w}×{h} frames but this render is {want_w}×{want_h} — \
                         use a different output folder, or turn Resume off to re-render",
                        out_dir.display()
                    ));
                }
                None => {
                    // Incomplete/unreadable: drop it and check the frame before it.
                    let _ = std::fs::remove_file(&path);
                    discarded += 1;
                    idx.pop();
                }
            }
        }
        Ok(format!("Resuming: no usable frames found, discarded {discarded} incomplete{partial_note}"))
    }

    /// Measure one normalize anchor: the escape-value range of keyframe frame `kfi`'s view at the
    /// fixed 480×270 measuring size and the keyframe's own iteration budget, and the distribution
    /// of its escape values (coloring plan C6b, for Equalize colors). `None` when the view
    /// has no range to measure (all interior, aux coloring, or not an escape-time family).
    ///
    /// Leaves the app holding that keyframe's fractal, budget and palette — the caller renders
    /// frames afterwards, and each frame sets all of these again for itself.
    #[allow(clippy::too_many_arguments)] // TODO (hygiene stage 7d): a TourRenderConfig-owned context
    fn measure_norm_anchor(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        pb: &Playback,
        fps: f64,
        kfi: u64,
        base_iter: u32,
        base_auto: bool,
        work_budget: u64,
    ) -> Option<anchor_file::Anchor> {
        const NORM_MEASURE_W: u32 = 480;
        const NORM_MEASURE_H: u32 = 270;
        let t = anchor_file::frame_time(kfi, fps, pb.total);
        let s = pb.sample(t);
        // (An L-system's values are positions along it, depths, headings: not a range.)
        if !s.fractal.is_escape_time() {
            return None;
        }
        self.install_tour_formula(&s);
        self.install_tour_masses(&s);
        self.fractal = s.fractal;
        self.julia_mode = s.julia && s.fractal.supports_julia();
        self.dual = s.dual;
        if let Some(c) = s.julia_c {
            self.julia_c = c;
        }
        let frame_budget = Self::sampled_iter_budget(&s, base_iter, base_auto);
        self.render_cfg.max_iter = frame_budget.max_iter;
        self.render_cfg.auto_iter = frame_budget.auto_iter;
        self.apply_sampled_settings(&s);
        // ⭐THE KEYFRAME'S view, set exactly as the frame loop sets a frame's. This pass used to
        // measure whatever the viewport held — the home view the render resets it to — so every
        // anchor was the HOME view's range at that keyframe's budget (measured: anchors at 1×, 8× and
        // 1e30× all had lo = 0.98594…, only hi growing with the budget), and a deep frame was mapped
        // through a range its escape values sit far outside: the palette flattened to a narrow band.
        // The span comes from the viewport, not the 480×270 measuring size, so the region measured
        // is the frame's own whatever the output size.
        self.viewport = fractadyne_core::Viewport::new(self.viewport.width_px, self.viewport.height_px);
        s.turn(&mut self.viewport);
        self.viewport.set_center_log2mag(s.cx, s.cy, s.logmag / std::f64::consts::LN_2);
        self.render_export_normalized(
            device,
            queue,
            &self.viewport,
            self.julia_mode,
            NORM_MEASURE_W,
            NORM_MEASURE_H,
            1,
            crate::render::NormRange::Anchor,
            None,
            None,
            work_budget,
        )
        .map(|(_, (range, eq))| anchor_file::Anchor { frame: kfi, t, range, eq })
    }

    /// Render a keyframe-tour script (TOML) to a numbered PNG frame sequence — the headless
    /// Build a tour's deepest frame's reference ([`DeepReference`]): its deepest keyframe's, at
    /// `width × height`, with that keyframe's fractal, Julia state and iteration budget — the tour
    /// alone decides it, so every process rendering part of the tour builds the same one. `None`
    /// when that frame takes none (the direct path, a dual view, an L-system, a custom formula).
    #[allow(clippy::too_many_arguments)]
    fn tour_deep_reference(&mut self, pb: &Playback, fps: f64, frames: u64, width: u32, height: u32, base_iter: u32, base_auto: bool) -> Option<DeepReference> {
        let (fi, zoom10) = pb.deepest_keyframe(fps, frames)?;
        let t = if pb.total <= 0.0 { 0.0 } else { (fi as f64 / fps).min(pb.total) };
        let s = pb.sample(t);
        if s.dual || s.custom.is_some() || s.masses.is_some() || !s.fractal.is_escape_time() {
            return None;
        }
        let key = DeepReference::key(&s);
        // Its state, as the frame loop sets it (the reference reads the fractal and Julia c) —
        // and back afterwards: it is built inside the loop, for the first frame that renders.
        let saved = (self.fractal, self.julia_mode, self.julia_c);
        self.fractal = s.fractal;
        self.julia_mode = s.julia && s.fractal.supports_julia();
        if let Some(c) = s.julia_c {
            self.julia_c = c;
        }
        let budget = Self::sampled_iter_budget(&s, base_iter, base_auto);
        let mut vp = fractadyne_core::Viewport::new(width as f64, height as f64);
        s.turn(&mut vp);
        vp.set_center_log2mag(s.cx, s.cy, s.logmag / std::f64::consts::LN_2);
        let inputs = self.export_reference_inputs_for(&vp, self.julia_mode, budget);
        // Watched: in a farm's run, the same orbit shared by another machine (or the controller's
        // pre-build) is taken the moment it lands in the cache, mid-build.
        let watch = self.export_reference_inputs_for(&vp, self.julia_mode, budget);
        let t0 = std::time::Instant::now();
        let built = inputs.map(|i| crate::render::build_reference_watching("fd-ref-tour-deep", i, watch));
        (self.fractal, self.julia_mode, self.julia_c) = saved;
        let reuse = built?.reuse_ref()?;
        say(&format!(
            "reference: the deepest frame's (frame {fi}, 1e{zoom10:.0}×), {} iterations at {} bits in {} — every frame it serves reuses it",
            reuse.prefix.len(),
            reuse.prec,
            fmt_hms(t0.elapsed().as_secs_f64())
        ));
        Some(DeepReference { reuse, key })
    }

    /// `--render-tour` mode for producing a deep-zoom dive video. Steps the timeline at a
    /// fixed `fps`, rendering each frame at `width×height` (× `ss` supersampling) via the
    /// offscreen export path. Blocking; assemble the frames afterward (e.g. with ffmpeg).
    pub(crate) fn render_tour_to_dir(
        &mut self,
        ctx: &egui::Context,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        script_path: &std::path::Path,
        cli: &TourRenderConfig,
    ) -> Result<String, String> {
        // The text is kept (not just parsed, as `read_script` does) because the normalize-anchor
        // file is keyed on it: anchors measured for one script must never color another.
        crumb_reading_script(script_path);
        let script_text = std::fs::read_to_string(script_path)
            .map_err(|e| format!("read {}: {e}", script_path.display()))?;
        let pb = resolve_script(
            parse_script_text(&script_text).map_err(|e| format!("{}: {e}", script_path.display()))?,
            None,
        )?;
        // `[render.coloring]`: the offline render colors as the tour says. (The run exits when it is
        // done, so there is nothing to hand back.)
        self.apply_tour_coloring(&pb.render);
        let cfg = cli.resolve(&pb.render, script_path);
        let (width, height, fps, out_dir, prefix) =
            (cfg.width, cfg.height, cfg.fps, cfg.out.clone(), cfg.prefix.clone());
        let (overwrite, resume, mp4) = (cli.overwrite, cli.resume, cfg.mp4.clone());
        let show_location = self.show_location || pb.render.show_location;
        // --segment: render just one chapter, keeping the GLOBAL frame numbering so its frames drop
        // straight back into the full sequence (re-cutting ten seconds of narration must not mean
        // re-rendering — or renumbering — the whole tour).
        let (first_frame, last_frame) = match &cli.segment {
            Some(name) => {
                let seg = pb.find_segment(name)?;
                say(&format!(
                    "Segment \"{}\" — {:.1}s to {:.1}s of \"{}\"",
                    seg.title, seg.start, seg.end, pb.name
                ));
                ((seg.start * fps).floor() as u64, (seg.end * fps).ceil() as u64)
            }
            None => (0, u64::MAX),
        };
        // Total frame count — the SAME formula on every machine, which is what the sharding below
        // depends on (all hosts must agree on F for the ranges to tile).
        let frames: u64 = tour_frame_count(pb.total, fps);
        let last_frame = last_frame.min(frames.saturating_sub(1));
        // --segments N --segment-index K: intersect the (possibly chapter-restricted) range with
        // this shard's half-open `[start, end)` — see `segment_range` for why the formula tiles.
        let (first_frame, last_frame) = if let Some(n) = cli.segments {
            if n == 0 {
                return Err("--segments must be at least 1".into());
            }
            let k = cli.segment_index.unwrap_or(0);
            if k >= n {
                return Err(format!(
                    "--segment-index {k} is out of range for --segments {n} (valid: 0..={})",
                    n - 1
                ));
            }
            let (s, e) = segment_range(frames, n as u64, k as u64);
            say(&format!(
                "Shard {k} of {n}: frames [{s}, {e}) of {frames} total ({} in this shard)",
                e - s
            ));
            if e <= s {
                return Ok(format!(
                    "Shard {k}/{n} is empty ({frames} frames split {n} ways) — nothing to render."
                ));
            }
            (first_frame.max(s), last_frame.min(e - 1))
        } else {
            (first_frame, last_frame)
        };
        // --frames A..B: intersect with the global frames [A, B) — a render farm's run. A range
        // that starts past the end is an error (a farm that hands out frames a tour does not have
        // is broken, and saying "nothing to render" would hide it); one that merely misses the
        // chapter or shard renders nothing, as an empty shard does.
        let (first_frame, last_frame) = match cli.frames {
            Some((a, b)) => {
                if a >= frames {
                    return Err(format!(
                        "--frames {a}..{b} starts past the end of this tour ({frames} frames: 0..{frames})"
                    ));
                }
                let (s, e) = (first_frame.max(a), last_frame.min(b - 1));
                if e < s {
                    return Ok(format!(
                        "--frames {a}..{b} selects none of frames {first_frame}..={last_frame} — nothing to render."
                    ));
                }
                (s, e)
            }
            None => (first_frame, last_frame),
        };
        // The iteration base, read BEFORE anything below changes `render_cfg`. Explained where the
        // frame loop applies it; needed this early because normalize anchors are keyed on it.
        let (base_iter, base_auto) = (
            pb.render.max_iter.unwrap_or_else(|| self.render_cfg.max_iter.max(500_000)),
            pb.render.auto_iter.unwrap_or(true),
        );
        let anchor_ctx = anchor_file::AnchorContext {
            script_digest: anchor_file::script_digest(&script_text),
            fps,
            frames,
            base_iter,
            base_auto,
            total: pb.total,
        };
        // --dry-run: report the plan and stop BEFORE touching the output directory, so a farm
        // script can verify its shards tile across hosts before committing hours of GPU.
        if cli.dry_run {
            let planned = (last_frame + 1).saturating_sub(first_frame);
            return Ok(format!(
                "Dry run: would render frames {first_frame}..={last_frame} ({planned} of {frames} \
                 total) at {width}×{height} ss{} to {}",
                cfg.ss,
                out_dir.display()
            ));
        }
        // Per-tile nominal-work cap for tour frames — conservatively below the interactive export's
        // 2e10 so that even a shallow, all-interior frame (BLA skips nothing there, so nominal work
        // ≈ real GPU steps) keeps each dispatch well under the ~2 s OS watchdog. It over-splits a
        // deep frame (nominal ≫ real), but many short tiles are safe; one long dispatch is not.
        const TOUR_WORK_BUDGET: u64 = 2_000_000_000;
        // Normalize anchors from a file, or into one. Both are settled here, BEFORE the output
        // folder is touched, so a refused file costs seconds and leaves no half-started render.
        if cli.dump_norm_anchors.is_some() && cli.norm_anchors.is_some() {
            return Err("--dump-norm-anchors and --norm-anchors cannot be combined: one writes the file the other reads".into());
        }
        if (cli.dump_norm_anchors.is_some() || cli.norm_anchors.is_some()) && !pb.render.normalize {
            return Err(format!(
                "{}: \"{}\" does not normalize ([render] normalize = true), so it has no normalize anchors",
                if cli.dump_norm_anchors.is_some() { "--dump-norm-anchors" } else { "--norm-anchors" },
                pb.name
            ));
        }
        if let Some(dump) = &cli.dump_norm_anchors {
            // The WHOLE tour's anchors whatever range was asked for: the file serves every machine
            // and every run, so it must not depend on which frames this invocation would render.
            self.dual = false;
            self.viewport = fractadyne_core::Viewport::new(width as f64, height as f64);
            let kf_frames = anchor_keyframe_frames(pb.kfs.iter().map(|k| k.at), fps, frames);
            let anchors = anchors_for_range(&kf_frames, 0, frames - 1, &mut |kfi| {
                self.measure_norm_anchor(device, queue, &pb, fps, kfi, base_iter, base_auto, TOUR_WORK_BUDGET)
            });
            let text = anchor_file::encode(&anchor_ctx, crate::sysinfo::APP_VERSION, crate::sysinfo::BUILD_GIT, &anchors);
            // Temp-then-rename, like the frames: a reader never sees half a file.
            let part = fractadyne_export::partial_path(dump);
            std::fs::write(&part, text)
                .and_then(|()| std::fs::rename(&part, dump))
                .map_err(|e| {
                    let _ = std::fs::remove_file(&part);
                    format!("write {}: {e}", dump.display())
                })?;
            return Ok(format!(
                "Wrote {} normalize anchor(s) from {} keyframe(s) of \"{}\" ({frames} frames at {fps} fps) to {}{}",
                anchors.len(),
                kf_frames.len(),
                pb.name,
                dump.display(),
                if anchors.is_empty() {
                    " — every keyframe view is all interior, so a render will fall back to render-order smoothing"
                } else {
                    ""
                }
            ));
        }
        let file_anchors: Option<Vec<anchor_file::Anchor>> = match &cli.norm_anchors {
            Some(p) => {
                let d = anchor_file::read(p, &anchor_ctx)?;
                if d.app_version != crate::sysinfo::APP_VERSION || d.git != crate::sysinfo::BUILD_GIT {
                    say(&format!(
                        "⚠ normalize: {} was measured by {} ({}), not this build ({} {}) — a different renderer may have measured different ranges",
                        p.display(),
                        d.app_version,
                        d.git,
                        crate::sysinfo::APP_VERSION,
                        crate::sysinfo::BUILD_GIT
                    ));
                }
                // ⭐A file of ranges alone (version 1) cannot color an equalized tour: rendering it
                // without Equalize colors would be a silently different palette (coloring plan C6b).
                if self.coloring.equalize > 0.0 && d.anchors.iter().any(|a| a.eq.is_none()) {
                    return Err(format!(
                        "{}: written by a build before Equalize colors reached tours, it holds the ranges but not the distributions this tour equalizes by — write it again with --dump-norm-anchors",
                        p.display()
                    ));
                }
                say(&format!(
                    "normalize: {} time-keyed range anchor(s) read from {} (not measured on this machine)",
                    d.anchors.len(),
                    p.display()
                ));
                Some(d.anchors)
            }
            None => None,
        };
        std::fs::create_dir_all(&out_dir)
            .map_err(|e| format!("create {}: {e}", out_dir.display()))?;
        write_render_status(&out_dir, "running");
        // Immediately-invoked closure so the status marker below brackets EVERY exit path —
        // the `?`s and early `return Ok(…)`s inside become the closure's returns.
        let render_result = (|| -> Result<String, String> {
        // Vet what is already there BEFORE rendering a frame, so a mismatch is reported in seconds
        // rather than after the render has appended to a sequence it can never complete.
        if resume {
            let note = Self::prepare_resume(&out_dir, &prefix, width, height)?;
            if !note.is_empty() {
                say(&note); // say() mirrors to the render log itself
            }
        }
        // Single-view offscreen render at the requested frame size.
        self.dual = false;
        // Iteration budget for frames whose keyframes don't state their own (`base_iter`, read at
        // the top): the script's `[render]` block decides when it says so, otherwise auto-scale
        // from a high base (a fixed low cap renders deep structure as blobs). The "match the
        // on-screen budget" export cap does NOT apply to tours — see `export_auto_iter_cap`;
        // without that exemption every deep frame here rendered flat. Per-keyframe `max_iter`
        // overrides this per frame.
        self.viewport = fractadyne_core::Viewport::new(width as f64, height as f64);
        self.export.width = width;
        self.export.ss = cfg.ss;
        let planned = (last_frame + 1).saturating_sub(first_frame);
        say(&format!(
            "Rendering tour \"{}\": {planned} frames at {width}×{height} ss{}, {fps} fps ({:.1}s)…",
            pb.name, self.export.ss, pb.total
        ));
        let farm_child = cli.farm_child;
        if farm_child {
            // The watermark is rasterized at this scale; a farm pins it (`cli::FARM_PIXELS_PER_POINT`)
            // so the mark does not depend on which machine's display rendered the frame. Printed so
            // a run's log shows the pin took effect.
            say(&format!(
                "farm child: frames {first_frame}..{} of {frames}, pixels_per_point {}",
                last_frame + 1,
                ctx.pixels_per_point()
            ));
        }
        // Encode PNGs on a small worker pool so compression overlaps the next frame's GPU render
        // (rendering a frame is CPU-bignum + GPU; PNG deflate is pure CPU — they run concurrently).
        // A bounded channel caps how many big frame buffers sit in RAM at once (~1 GB budget), so the
        // main thread blocks (backpressure) rather than the process ballooning on a large deep tour.
        let frame_bytes = (width as u64) * (height as u64) * 16;
        let inflight = (1_000_000_000u64 / frame_bytes.max(1)).clamp(2, 8) as usize;
        let workers = inflight.clamp(1, 3);
        let (enc_tx, enc_rx) = std::sync::mpsc::sync_channel::<EncodeJob>(inflight.saturating_sub(workers).max(1));
        let enc_rx = std::sync::Arc::new(std::sync::Mutex::new(enc_rx));
        let enc_err: std::sync::Arc<std::sync::Mutex<Option<String>>> = std::sync::Arc::new(std::sync::Mutex::new(None));
        // Write retries survived across the whole render, for the summary line (user request
        // 2026-08-17 — the retry loop below is what keeps a rebooting SMB host from killing an
        // overnight render at frame 6721).
        let enc_retries = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let encoders: Vec<_> = (0..workers)
            .map(|_| {
                let rx = enc_rx.clone();
                let err = enc_err.clone();
                let retries = enc_retries.clone();
                std::thread::spawn(move || loop {
                    // Hold the lock only across recv() (fast dequeue); encode without it so workers
                    // compress in parallel.
                    // Poison-recover: if another encoder panicked while holding the lock, keep
                    // draining rather than cascading the panic across every worker.
                    let job = { rx.lock().unwrap_or_else(|e| e.into_inner()).recv() };
                    let job = match job {
                        Ok(j) => j,
                        Err(_) => break, // channel closed → all frames handed off
                    };
                    // Retry-with-backoff around the write: the frame's pixels stay in `job` until
                    // a write SUCCEEDS or the policy says fatal. While this loop waits, the
                    // bounded encode channel fills and the render loop blocks on send — correct
                    // (no GPU burned on frames we cannot store), and the log lines below are what
                    // keep that state distinguishable from a hang.
                    let mut attempt: u32 = 0;
                    let mut waited = std::time::Duration::ZERO;
                    loop {
                        match fractadyne_export::write_png(&job.path, job.w, job.h, &job.px, Some(&job.meta)) {
                            Ok(()) => {
                                if attempt > 0 {
                                    crate::diag::log_line(
                                        "export",
                                        &format!(
                                            "frame {} written after {attempt} retr{} ({}s waiting on the destination)",
                                            job.fi,
                                            if attempt == 1 { "y" } else { "ies" },
                                            waited.as_secs()
                                        ),
                                    );
                                }
                                if farm_child {
                                    say(&frame_done_line(&job.path, job.fi, job.render_ms, job.ref_src));
                                }
                                break;
                            }
                            Err(e) => {
                                // No cleanup here: `write_png` writes `<frame>.part` and renames it
                                // into place only once complete, removing the partial itself on any
                                // failure — so a frame name never holds half a PNG (one truncated
                                // by a single byte decodes as complete, and `--resume` would keep
                                // it). Deleting `job.path` here, as this once did, would destroy the
                                // previous COMPLETE frame when an overwrite failed.
                                // A non-I/O failure is an encode bug, not a destination
                                // problem — no amount of waiting fixes it.
                                let verdict = match e.io_kind() {
                                    Some(kind) => fractadyne_export::write_retry_policy(kind, waited, attempt),
                                    None => fractadyne_export::WriteVerdict::Fatal,
                                };
                                let kind = e.io_kind();
                                match verdict {
                                    fractadyne_export::WriteVerdict::RetryAfter(d) => {
                                        attempt += 1;
                                        retries.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                        crate::diag::log_line(
                                            "export",
                                            &format!(
                                                "frame {}: write failed ({e}; {kind:?}) — waiting for the destination, retry {attempt} in {}s ({}s waited so far)",
                                                job.fi,
                                                d.as_secs(),
                                                waited.as_secs()
                                            ),
                                        );
                                        // The render loop may be blocked on the full encode queue
                                        // behind us; stamp liveness so the hang watchdog reports
                                        // the truth (waiting, not wedged).
                                        crate::diag::alive();
                                        std::thread::sleep(d);
                                        waited += d;
                                    }
                                    fractadyne_export::WriteVerdict::Fatal => {
                                        let mut slot = err.lock().unwrap_or_else(|e| e.into_inner());
                                        if slot.is_none() {
                                            *slot = Some(format!(
                                                "frame {}: {e} ({kind:?}; {attempt} retries, {}s waited — completed frames are intact, --resume continues from the gap)",
                                                job.fi,
                                                waited.as_secs()
                                            ));
                                        }
                                        break;
                                    }
                                }
                            }
                        }
                    }
                })
            })
            .collect();
        // Reference pipeline: frame N+1's bignum reference (orbit + SA + BLA) is computed on a worker
        // while frame N renders on the GPU, so the deep-zoom reference stall overlaps the render.
        let mut pending_ref: Option<(u64, crate::render::PendingReference)> = None;
        // Overwrite policy: `overwrite_all` skips the per-frame prompt; `canceled` breaks the render.
        let mut overwrite_all = overwrite;
        let mut canceled = false;
        // Tour normalize, LEGACY fallback half: the render-order EMA survives only for the
        // degenerate case where no time-keyed anchor could be measured (see the anchor pass
        // below) — everywhere else the mapping is `NormRange::Fixed` from the anchors, and this
        // variable never feeds a frame. The one-shot flag keeps an oversized frame warning once
        // rather than per-frame.
        let mut norm_range: Option<crate::render::NormReading> = None;
        let mut norm_oversize_warned = false;
        // The trap fit is said once, with the first frame's windows (`fit_trap_to_frame`), and the
        // layer's likewise (`fit_layer_to_frame`).
        let mut trap_fit_told = false;
        let mut layer_fit_told = false;
        // The exports' fixed shader and pipelines, kept on this device for the whole tour
        // (`fractadyne_gpu::ExportCache`): every frame built them again, tens of ms each.
        let export_cache = fractadyne_gpu::ExportCache::new(device);
        let want_normalize = pb.render.normalize;
        // (`TOUR_WORK_BUDGET`, the per-tile dispatch cap, is defined above the anchor handling.)
        // The reference lookahead is skipped when the next one would eat into the headroom
        // (`render::est_ref_bytes`, `render::REF_MEM_MARGIN`).
        use crate::render::{est_ref_bytes, REF_MEM_MARGIN as TOUR_MEM_MARGIN};
        let mut low_mem_warned = false;
        let mut ls_budget_warned = false;
        // Render ORDER. Sequential is the plain range; progressive is the temporal bisection
        // (keyframes first, then the largest gaps); deepest is by decreasing magnification — every
        // frame still lands at its correct `frame_%05d` index, so `--resume` and the final mp4
        // assembly are order-blind.
        let order: Vec<u64> = if cli.order == FrameOrder::Deepest {
            say(
                "Render order: deepest first — the deepest frames render first, and each frame \
                 reuses the reference of a deeper frame already rendered where it can",
            );
            let t_of = |i: u64| if pb.total <= 0.0 { 0.0 } else { (i as f64 / fps).min(pb.total) };
            deepest_frame_order(first_frame, last_frame, |i| pb.logmag_at(t_of(i)))
        } else if cli.order == FrameOrder::Progressive {
            let kf_frames: Vec<u64> = pb
                .kfs
                .iter()
                .map(|k| ((k.at * fps).round() as u64).min(last_frame))
                .collect();
            say(
                "Render order: progressive — keyframes first, then bisecting the largest gaps; \
                 a coarse flip-book of the whole tour appears first and refines to full rate",
            );
            // (Normalize used to warn here: its range was smoothed in RENDER order, so
            // bisection shimmered at refinement boundaries. The time-keyed anchors below made
            // the mapping order-blind, so progressive + normalize is now a first-class path.)
            progressive_frame_order(first_frame, last_frame, &kf_frames)
        } else {
            (first_frame..=last_frame).collect()
        };
        // ── Dissolve support ───────────────────────────────────────────────────────────────────
        // A dissolve blends against the frame that PRECEDED it, so it needs the frames to arrive in
        // temporal order. Under `progressive` (bisecting order), `deepest` (by depth) or a
        // `--segment`/shard whose first frame is already mid-dissolve, that predecessor has not been
        // rendered in this run, so the dissolve degrades to a cut. Say so ONCE, up front: a dissolve
        // that silently became a cut is a wrong deliverable, and the failure is invisible in any
        // individual frame.
        let sequential = cli.order == FrameOrder::Sequential;
        let dissolve_used = pb.has_dissolve() && sequential;
        if pb.has_dissolve() && !sequential {
            say(&format!(
                "⚠ dissolve + {} order: a dissolve mixes each frame with the one before it, \
                 which this order does not render first — dissolves will appear as hard cuts. \
                 Use the default sequential order for delivery.",
                cli.order.word()
            ));
        }
        // ⭐Time-keyed normalize ranges (the "palette mapping moves" fix, sequence half): the
        // range a frame APPLIES is decided by the tour's own time axis, never by render
        // history. One canonical measuring pass per keyframe view — small fixed resolution,
        // the keyframe's own iteration budget — yields (t, range) anchors; every frame
        // interpolates between them (`norm_anchor_range`). The mapping is therefore identical
        // whatever the render order, across `--resume` restarts, and across `--segment` shards
        // (on identical hardware — cross-GPU escape values differ, as everywhere). Measured
        // before this existed: sequential vs `--order progressive` on a 2-keyframe probe
        // disagreed on 5 of 6 frames, up to maxΔ 247/255 over 97% of the pixels.
        // The measuring resolution is FIXED so the mapping is also output-size-independent
        // (a 720p preview and the 4K final share one palette). An all-interior or aux-colored
        // keyframe measures nothing and is skipped; if NO anchor measures, the legacy EMA
        // fallback above still runs. With `--norm-anchors` the anchors come from the file
        // instead, measured once for every machine (cross-GPU escape values differ, so per-machine
        // measurement is exactly what a multi-machine render must not do).
        //
        // ⭐Equalize colors (coloring plan C6b) the same way: each anchor also holds the distribution
        // of its keyframe's escape values, and a frame is equalized by their blend at its time
        // (`norm_anchor_eq`), never by its own measurement, which would flicker frame to frame.
        let anchors: Vec<anchor_file::Anchor> = match file_anchors {
            Some(a) => a,
            None if want_normalize => {
                let kf_frames = anchor_keyframe_frames(pb.kfs.iter().map(|k| k.at), fps, frames);
                let a = anchors_for_range(&kf_frames, first_frame, last_frame, &mut |kfi| {
                    self.measure_norm_anchor(device, queue, &pb, fps, kfi, base_iter, base_auto, TOUR_WORK_BUDGET)
                });
                if !a.is_empty() {
                    say(&format!(
                        "normalize: {} time-keyed range anchor(s) measured at the keyframes{} — the \
                         palette mapping is identical in any render order, across --resume, and \
                         across shards",
                        a.len(),
                        if self.coloring.equalize > 0.0 { ", with the distributions Equalize colors blends" } else { "" }
                    ));
                }
                a
            }
            None => Vec::new(),
        };
        let norm_anchors: Vec<(f64, (f32, f32))> = anchors.iter().map(|a| (a.t, a.range)).collect();
        // All or none: a file's anchors carry them by its version, measured ones always.
        let eq_anchors: Vec<(f64, fractadyne_core::coloring::Quantiles)> =
            if anchors.iter().all(|a| a.eq.is_some()) { anchors.iter().filter_map(|a| Some((a.t, a.eq?))).collect() } else { Vec::new() };
        // The deepest frame's reference, reused by every frame it serves ([`DeepReference`]):
        // built for the first frame that renders AND shows the deepest keyframe's center — a
        // resume with nothing left, or a run of another chapter's frames, never pays for it. That
        // rule reads the tour alone, so every process rendering part of it decides the same.
        // `--no-reference-reuse` builds each frame's own.
        let mut deep_state: Option<Option<DeepReference>> = cli.no_reference_reuse.then_some(None);
        let deep_target = match &deep_state {
            Some(_) => None,
            None => pb.deepest_keyframe(fps, frames).map(|(fi, _)| {
                let s = pb.sample(if pb.total <= 0.0 { 0.0 } else { (fi as f64 / fps).min(pb.total) });
                (DeepReference::key(&s), s.cx, s.cy)
            }),
        };
        let (mut refs_reused, mut refs_own) = (0u64, 0u64);
        // Deepest first: the references of the deeper frames already rendered, for the next frames
        // to reuse ([`RefChain`]). Every frame's reference is then built HERE, before it renders,
        // so the next frame's lookahead can be handed it. Empty in the other orders.
        let chained = cli.order == FrameOrder::Deepest && !cli.no_reference_reuse;
        let mut chain = RefChain::default();
        // The last frame that is not itself mid-dissolve: what a dissolve rises through.
        let mut frozen_frame: Option<(u32, u32, Vec<f32>)> = None;
        let started = std::time::Instant::now();
        // A deep frame renders for a minute with no line of its own: its passes are the sign of life
        // the hang watchdog needs (`diag::liveness_pump`; until the render returns).
        let _liveness = crate::diag::liveness_pump();
        for (pos, &fi) in order.iter().enumerate() {
            let t = if pb.total <= 0.0 { 0.0 } else { (fi as f64 / fps).min(pb.total) };
            let s = pb.sample(t);
            let frame_budget = self.enter_tour_frame(&s, base_iter, base_auto);
            // Output path for this frame; ask before clobbering an existing one (unless overwriting).
            let frame_path = out_dir.join(format!("{prefix}_{fi:05}.png"));
            // Resume: a frame that's already on disk is assumed complete — skip it silently and
            // render only what's missing (no prompt, no re-render). This is what makes an
            // interrupted render restartable.
            if resume && frame_path.exists() {
                continue;
            }
            if !overwrite_all && frame_path.exists() {
                match prompt_overwrite(&frame_path)? {
                    OverwriteChoice::Yes => {}
                    OverwriteChoice::YesAll => overwrite_all = true,
                    OverwriteChoice::No => continue,
                    OverwriteChoice::Quit => {
                        canceled = true;
                        break;
                    }
                }
            }
            let frame_t0 = std::time::Instant::now();
            if deep_state.is_none() {
                let shows = deep_target.as_ref().is_some_and(|(key, dcx, dcy)| {
                    let mut vp = fractadyne_core::Viewport::new(width as f64, height as f64);
                    s.turn(&mut vp);
                    vp.set_center_log2mag(s.cx.clone(), s.cy.clone(), s.logmag / std::f64::consts::LN_2);
                    let (x, y) = vp.complex_to_pixel(dcx, dcy);
                    DeepReference::key(&s) == *key && x >= 0.0 && y >= 0.0 && x < width as f64 && y < height as f64
                });
                if shows {
                    deep_state = Some(self.tour_deep_reference(&pb, fps, frames, width, height, base_iter, base_auto));
                }
            }
            let deep = deep_state.as_ref().and_then(|d| d.as_ref());
            // Claim frame `fi`'s precomputed reference if the previous iteration started one for it.
            let mut this_ref = match pending_ref.take() {
                // A deep build can take minutes: waited for with liveness stamped — and an orbit
                // for this frame that lands in the cache meanwhile (a render farm's) is taken.
                Some((idx, p)) if idx == fi => p.wait(),
                _ => None,
            };
            // None started (the first frame, or a lookahead skipped): this frame's own, here — from
            // the deepest frame's, or (deepest first) a deeper frame's, where one serves. Deepest
            // first builds it here in any case, for the next frame to be handed.
            if this_ref.is_none() && !self.dual {
                let mut cands = chain.candidates(&s);
                cands.extend(deep.filter(|d| d.serves(&s)).map(|d| &d.reuse));
                if chained || !cands.is_empty() {
                    let mut vp = fractadyne_core::Viewport::new(width as f64, height as f64);
                    s.turn(&mut vp);
                    vp.set_center_log2mag(s.cx.clone(), s.cy.clone(), s.logmag / std::f64::consts::LN_2);
                    if let Some(inp) = self.export_reference_inputs_for(&vp, self.julia_mode, frame_budget) {
                        let inp = match crate::render::pick_reuse(&inp, &cands) {
                            Some(r) => inp.with_reuse(r.clone()),
                            None => inp,
                        };
                        this_ref = Some(crate::render::build_reference_watching("fd-ref-tour", inp, None));
                    }
                }
            }
            if chained {
                if let Some(r) = this_ref.as_ref().and_then(|r| r.reuse_ref()) {
                    chain.remember(&s, r);
                }
            }
            match &this_ref {
                Some(r) if r.was_reused() => refs_reused += 1,
                Some(_) => refs_own += 1,
                None => {}
            }
            // Kick off the NEXT frame's reference now (overlaps this frame's render + encode) —
            // the next frame IN RENDER ORDER, which under `--order progressive` is not `fi + 1`.
            // Only when both this frame and its successor are single-view with the same
            // fractal/Julia state, so `self`'s current fractal/julia_c (set above) validly
            // describe the successor's reference.
            pending_ref = None;
            let next_fi = order.get(pos + 1).copied();
            // (An L-system has no reference orbit to prefetch.)
            if let (false, true, Some(nfi)) = (self.dual, s.fractal.is_escape_time(), next_fi) {
                let t2 = if pb.total <= 0.0 { 0.0 } else { (nfi as f64 / fps).min(pb.total) };
                let s2 = pb.sample(t2);
                if !s2.dual && s2.fractal == s.fractal && s2.julia == s.julia && s2.julia_c == s.julia_c {
                    // ⭐The SUCCESSOR's budget, not `render_cfg`'s: the latter still holds THIS
                    // frame's per-keyframe count, and per-keyframe `max_iter` interpolates
                    // geometrically, so it differs on nearly every frame of a dive — which made the
                    // consumer reject the prefetch and rebuild it synchronously instead.
                    // (Taken before `s2`'s bignum center is moved into the viewport below.)
                    let budget2 = Self::sampled_iter_budget(&s2, base_iter, base_auto);
                    // Its coloring too, for the reference below (taken here for the same reason).
                    let next_coloring = self.sampled_coloring_spec(&s2);
                    // The references the successor may take: deeper frames' (deepest first) and the
                    // deepest frame's, where they serve it.
                    let mut cands2 = chain.candidates(&s2);
                    cands2.extend(deep.filter(|d| d.serves(&s2)).map(|d| &d.reuse));
                    let mut vp2 = fractadyne_core::Viewport::new(width as f64, height as f64);
                    s2.turn(&mut vp2);
                    vp2.set_center_log2mag(s2.cx, s2.cy, s2.logmag / std::f64::consts::LN_2);
                    // Only prefetch the NEXT reference if it will fit alongside the one still
                    // resident for THIS frame — otherwise two big bignum references at once OOM the
                    // process (measured: an 8M-sample pair ~2.3 GB each killed a 32 GB render at
                    // frame 221/233). When memory is tight, skip the lookahead and let frame N+1
                    // build synchronously (one reference resident at a time) — slower, never fatal.
                    let est = est_ref_bytes(self.render_cfg.max_iter, vp2.precision);
                    let room = crate::sysinfo::available_memory()
                        .is_none_or(|avail| est.saturating_add(TOUR_MEM_MARGIN) < avail);
                    if room {
                        // With the SUCCESSOR's trap phases: its BLA tree folds its trap's distances,
                        // and a tree for this frame's phase fails `precomputed_matches` there.
                        let held = (self.coloring.trap_place, self.coloring.interior_trap_place);
                        s2.phases.apply(&mut self.coloring.trap_place, &mut self.coloring.interior_trap_place);
                        // ⭐And with its custom formula and values: a reference is their orbit. Built
                        // with this frame's, it drew the successor with them (2026-11-30).
                        let held_custom = s2.custom.clone().map(|c| self.custom.replace(c));
                        // And with its masses (format 7): a reference with them is their orbit.
                        let held_masses = std::mem::replace(&mut self.masses, s2.masses.clone());
                        // ⭐And with its coloring (format 6): whether the reference may skip iterations
                        // is the coloring's to say, and built for this frame's Smooth it skipped
                        // iterations the successor's stripe average needed (2026-12-08, the self-test
                        // `tour-coloring`; `precomputed_matches` now refuses such a reference).
                        let held_coloring = next_coloring.as_ref().map(|_| self.coloring_spec());
                        if let Some(spec) = &next_coloring {
                            self.apply_coloring_spec(spec);
                        }
                        let spawned = self.spawn_export_reference_reusing(&vp2, self.julia_mode, budget2, &cands2);
                        if let Some(spec) = &held_coloring {
                            self.apply_coloring_spec(spec);
                        }
                        if let Some(c) = held_custom {
                            self.custom = c;
                        }
                        self.masses = held_masses;
                        (self.coloring.trap_place, self.coloring.interior_trap_place) = held;
                        if let Some(p) = spawned {
                            pending_ref = Some((nfi, p));
                        }
                    } else if !low_mem_warned {
                        let avail = crate::sysinfo::available_memory().unwrap_or(0);
                        say(&format!(
                            "⚠ low memory (~{:.1} GB free, next reference ~{:.1} GB) — building \
                             references synchronously to avoid an out-of-memory abort",
                            avail as f64 / 1e9,
                            est as f64 / 1e9,
                        ));
                        low_mem_warned = true;
                    }
                }
            }
            crate::diag::breadcrumb(format!("tour frame {}/{frames}", fi + 1));
            let progress = std::sync::atomic::AtomicU32::new(0);
            let cancel = std::sync::atomic::AtomicBool::new(false);
            // A dual frame's pane, its trap palettes and statistics layer fitted to its own values as a
            // single frame's are below: the live view fits each pane to its own, and without this a
            // dual tour drew the inside's trap at the fixed rate, flat where the window shades it (the
            // user's three-body session, 2026-12-14). Also the trap fit's reading, for the log.
            let render = |app: &mut Self,
                          vp: &fractadyne_core::Viewport,
                          julia: bool,
                          w: u32,
                          vg|
             -> Result<(fractadyne_gpu::ExportResult, Option<crate::render::TrapFrameFit>), String> {
                let mut req = app.current_export_request_for(vp, julia);
                req.width = w;
                req.height = height;
                req.ss = app.export.ss;
                req.max_iter = req.max_iter.max(200);
                req.vignette = vg;
                req.work_budget = Some(TOUR_WORK_BUDGET); // bound each tile's dispatch (TDR-safe)
                let fit = if app.trap_fit_wanted() {
                    app.fit_trap_to_frame(device, queue, &mut req, &cancel)
                } else {
                    None
                };
                app.fit_layer_to_frame(device, queue, &mut req);
                fractadyne_gpu::render_export_cached(device, queue, &req, &progress, &cancel, &export_cache)
                    .map(|r| (r, fit))
                    .map_err(|e| format!("frame {fi}: {e}"))
            };
            // A dual frame's Julia pane and split, as drawn, for the view embedded in its PNG below: the
            // frame draws them from the script, not from the session's own, which the view text used to
            // read (a three-body film frame reopened with the session's split and Julia pane, 2026-12-16).
            let mut frame_dual: Option<(fractadyne_core::Viewport, f32)> = None;
            let (mut px, rw, rh) = if s.fractal == FractalKind::LSystem {
                // An L-system: walked and drawn by its segment pass (`lsystem_view::export`).
                self.viewport = fractadyne_core::Viewport::new(width as f64, height as f64);
                self.viewport.set_center_log2mag(s.cx, s.cy, s.logmag / std::f64::consts::LN_2);
                let r = self.lsystem_tour_frame(device, queue, [width, height]).map_err(|e| format!("frame {fi}: {e}"))?;
                if r.stopped && !ls_budget_warned {
                    say("⚠ an L-system frame passed the 4,000,000-segment budget and is incomplete — fix its order lower");
                    ls_budget_warned = true;
                }
                (r.pixels, r.width, r.height)
            } else if self.dual {
                // Side-by-side: Mandelbrot (left) | its Julia set (right). The split follows the
                // script's `dual_split` (what the divider sets live), defaulting to half — before
                // this the offline renderer hardcoded `width / 2`, so a rendered tour could not
                // match the playback it was rendering. The two panel widths must SUM to `width`
                // (derive the right from the left, never round both) or an odd width silently
                // loses or gains a column against the requested frame size.
                let split = s.dual_split.unwrap_or(0.5);
                let (lw, rw_panel) = crate::dual_panel_widths(width, split);
                self.viewport = fractadyne_core::Viewport::new(lw as f64, height as f64);
                s.turn(&mut self.viewport);
                self.viewport.set_center_log2mag(s.cx, s.cy, s.logmag / std::f64::consts::LN_2);
                // The Julia pane as the script frames it (format 12), else as it always was: centered on
                // 0, 3.2 units tall.
                let mut jvp = fractadyne_core::Viewport::new(rw_panel as f64, height as f64);
                if let Some(v) = &s.julia_view {
                    v.frame(&mut jvp);
                } else {
                    jvp.center_x = fractadyne_core::BigFloat::from_f64(0.0, 64);
                    jvp.center_y = fractadyne_core::BigFloat::from_f64(0.0, 64);
                    jvp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.2 / height as f64);
                    jvp.precision = 64;
                }
                frame_dual = Some((jvp.clone(), split));
                let mvp = self.viewport.clone();
                let (mut mr, mfit) = render(self, &mvp, false, lw, fractadyne_gpu::Vignette::default())?;
                let (mut jr, jfit) = render(self, &jvp, true, rw_panel, fractadyne_gpu::Vignette::default())?;
                if self.trap_fit_wanted() && !trap_fit_told {
                    let said = |f: Option<crate::render::TrapFrameFit>| match f {
                        Some(f) => format!("window {:?}, inside {:?}, {} values", f.window, f.inside, f.samples),
                        None => "not measured; the fixed rate".into(),
                    };
                    say(&format!(
                        "the orbit trap's palettes are fitted to each pane's own values, as the live view fits them (first frame: the set {}; the Julia set {})",
                        said(mfit),
                        said(jfit)
                    ));
                    trap_fit_told = true;
                }
                let show = (s.mass_markers, s.mass_grid, s.mass_trails);
                let orbits = (s.orbit.filter(|_| s.orbits), s.orbit_look);
                self.stamp_tour_orbits(orbits, &mut mr.pixels, mr.width, mr.height, &self.viewport, false);
                self.stamp_tour_masses(show, &mut mr.pixels, mr.width, mr.height, &self.viewport);
                self.stamp_tour_masses(show, &mut jr.pixels, jr.width, jr.height, &jvp);
                let (w, h, p) = crate::stitch_side_by_side(&mr, &jr);
                (p, w, h)
            } else {
                self.viewport = fractadyne_core::Viewport::new(width as f64, height as f64);
                s.turn(&mut self.viewport);
                self.viewport.set_center_log2mag(s.cx, s.cy, s.logmag / std::f64::consts::LN_2);
                let vg = vignette_for(&pb.spotlights, &self.viewport, t);
                let ss = self.export.ss;
                // Only attempt the normalized path when the supersampled buffer fits its
                // single-texture color cap — otherwise warn ONCE and render normally, so a big
                // normalized render is never silently un-normalized (nor does it lose the
                // pipelined reference to a `take()` that the fallback then can't use).
                let over_cap = (width * ss) as u64 * (height * ss) as u64 > 40_000_000;
                if want_normalize && over_cap && !norm_oversize_warned {
                    say(&format!(
                        "⚠ normalize: {width}×{height} ss{ss} exceeds the ~40 Mpx normalized color \
                         cap — rendering this tour UN-normalized (deep frames may alias). Lower ss \
                         or size, or wait for the tiled normalized color pass."
                    ));
                    norm_oversize_warned = true;
                }
                // The normalized path returns `None` for an all-interior frame or aux coloring; in
                // that case fall through to the normal render (with the reference it handed back).
                let normalized = if want_normalize && !over_cap {
                    let spec = match norm_anchor_range(&norm_anchors, t) {
                        Some(r) => crate::render::NormRange::Fixed(r, norm_anchor_eq(&eq_anchors, t)),
                        None => crate::render::NormRange::Ema(norm_range),
                    };
                    self.render_export_normalized(
                        device, queue, &self.viewport, self.julia_mode, width, height, ss,
                        spec, this_ref.take(), None, TOUR_WORK_BUDGET,
                    )
                } else {
                    None
                };
                match normalized {
                    Some((r, reading)) => {
                        norm_range = Some(reading);
                        (r.pixels, r.width, r.height)
                    }
                    None => {
                        // Single view: pipelined precomputed reference (falls back to sync internally).
                        let mut req = self
                            .current_export_request_with_ref(&self.viewport, self.julia_mode, this_ref);
                        req.width = width;
                        req.height = height;
                        req.ss = self.export.ss;
                        req.max_iter = req.max_iter.max(200);
                        req.vignette = vg;
                        req.work_budget = Some(TOUR_WORK_BUDGET); // bound each tile's dispatch (TDR-safe)
                        // The orbit trap's palettes fitted to this frame's own values, as the live
                        // view fits them to the screen's ("Always fit range", the inside's fit).
                        if self.trap_fit_wanted() {
                            let fit = self.fit_trap_to_frame(device, queue, &mut req, &cancel);
                            if !trap_fit_told {
                                say(&format!(
                                    "the orbit trap's palettes are fitted to each frame's own values, as the live view fits them (first frame: {})",
                                    match fit {
                                        Some(f) => format!("window {:?}, inside {:?}, {} values", f.window, f.inside, f.samples),
                                        None => "not measured; the fixed rate".into(),
                                    }
                                ));
                                trap_fit_told = true;
                            }
                            // Beside the live view's own trap and inside readings.
                            if crate::diag::trace_on("accum") {
                                crate::diag::trace("accum", format!("tour frame {fi}: trap fit {fit:?}"));
                            }
                        }
                        // ...and the statistics the layer, the bump and the gloss draw (`layer_fit`).
                        let layer_fit = self.fit_layer_to_frame(device, queue, &mut req);
                        if layer_fit.is_some() && !layer_fit_told {
                            say(&format!("the statistics layer is fitted to each frame's own values (first frame: {layer_fit:?})"));
                            layer_fit_told = true;
                        }
                        let r = fractadyne_gpu::render_export_cached(device, queue, &req, &progress, &cancel, &export_cache)
                            .map_err(|e| format!("frame {fi}: {e}"))?;
                        (r.pixels, r.width, r.height)
                    }
                }
            };
            // The orbit, then the masses' grid and markers, on the picture and under everything written
            // over it (the dual view's two panels have theirs already).
            if !self.dual {
                let orbits = (s.orbit.filter(|_| s.orbits), s.orbit_look);
                self.stamp_tour_orbits(orbits, &mut px, rw, rh, &self.viewport, self.julia_mode);
                let show = (s.mass_markers, s.mass_grid, s.mass_trails);
                self.stamp_tour_masses(show, &mut px, rw, rh, &self.viewport);
            }
            self.apply_watermark(&mut px, rw, rh);
            let mut placed_labels: Vec<egui::Rect> = Vec::new();
            for cap in &pb.captions {
                let a = cap.alpha_at(t);
                if a > 0.0 {
                    if let Some(r) = stamp_caption(ctx, &mut px, rw, rh, cap, a) {
                        placed_labels.push(r); // callouts avoid caption text too
                    }
                }
            }
            for co in &pb.callouts {
                let a = co.alpha_at(t);
                if a <= 0.0 {
                    continue;
                }
                let (vpx, vpy) = self.viewport.complex_to_pixel(&co.cx, &co.cy);
                if vpx >= 0.0 && vpy >= 0.0 && vpx < rw as f64 && vpy < rh as f64 {
                    stamp_callout(ctx, &mut px, rw, rh, co, vpx as f32, vpy as f32, a, &mut placed_labels);
                }
            }

            // Location HUD (single view only — meaningless on the split dual frame).
            if show_location && !s.dual {
                stamp_location(ctx, &mut px, rw, rh, &self.viewport);
            }
            // ── TRANSITIONS ────────────────────────────────────────────────────────────────────
            // Applied LAST, after the watermark, captions, callouts and orbit overlay, so the whole
            // composed picture fades together. A caption that stayed at full brightness while the
            // fractal behind it sank to black would look like a bug, not a transition.
            //
            // Deliberately a pixel operation on the finished frame: it costs one pass over the
            // buffer, never a second render, and it cannot perturb the iteration budget or the
            // reference — so nothing the frame-cost controller measures changes because a tour
            // happens to be dissolving.
            match pb.transition_at(t) {
                None => {}
                Some(crate::scripting::Composite::Scale(a)) => {
                    // Toward black. Alpha is left untouched: these frames are opaque, and scaling
                    // it would produce a transparent PNG rather than a dark one.
                    for p in px.chunks_exact_mut(4) {
                        p[0] *= a;
                        p[1] *= a;
                        p[2] *= a;
                    }
                }
                Some(crate::scripting::Composite::Blend(a)) => {
                    // Mix the frozen pre-transition frame under this one. `frozen` is only ever
                    // Some when the render is SEQUENTIAL and the same size — see where it is set.
                    match &frozen_frame {
                        Some((fw, fh, fpx)) if *fw == rw && *fh == rh && fpx.len() == px.len() => {
                            for (p, f) in px.chunks_exact_mut(4).zip(fpx.chunks_exact(4)) {
                                p[0] = f[0] * (1.0 - a) + p[0] * a;
                                p[1] = f[1] * (1.0 - a) + p[1] * a;
                                p[2] = f[2] * (1.0 - a) + p[2] * a;
                            }
                        }
                        // No usable frozen frame: fall through as a hard cut. Warned once at the
                        // top of the render rather than per frame, because a dissolve that silently
                        // became a cut is a wrong deliverable, not a wrong pixel.
                        _ => {}
                    }
                }
            }
            // Freeze the last frame that is NOT itself mid-dissolve; that is the picture a
            // subsequent dissolve rises through. Skipping mid-dissolve frames matters: blending
            // against an already-blended frame compounds the mix and the fade never reaches 100%.
            if dissolve_used
                && !matches!(pb.transition_at(t), Some(crate::scripting::Composite::Blend(_)))
            {
                frozen_frame = Some((rw, rh, px.clone()));
            }
            // Surface any earlier encode failure before enqueuing more work.
            if let Some(e) = enc_err.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                return Err(e.clone());
            }
            // THIS frame's view, embedded in its PNG. It used to be captured once before the loop,
            // after the viewport was reset to the home view — so every frame of every tour carried
            // the home view's metadata, and dropping a frame into the app opened the wrong place.
            let meta = match &frame_dual {
                Some((jvp, split)) => self.view_metadata_of(&self.viewport, false, Some((jvp, *split)), true),
                None => self.view_metadata(),
            };
            // Hand the finished frame to the encoder pool; blocks if the queue is full (backpressure).
            let render_ms = frame_t0.elapsed().as_millis() as u64;
            let ref_src = match self.ref_source.swap(0, std::sync::atomic::Ordering::Relaxed) {
                3 => "fresh",
                2 => "cache",
                1 => "reused",
                _ => "none",
            };
            enc_tx
                .send(EncodeJob { path: frame_path, w: rw, h: rh, px, fi, meta, render_ms, ref_src })
                .map_err(|_| format!("frame {fi}: encoder thread stopped"))?;
            // Position in the ORDER, not the frame index — under progressive order `fi` says
            // nothing about how much work is done.
            if (pos + 1) % 10 == 0 || pos + 1 == order.len() {
                let done = (pos + 1) as u64;
                let elapsed = started.elapsed().as_secs_f64();
                let rate = if elapsed > 0.0 { done as f64 / elapsed } else { 0.0 };
                let eta = if rate > 0.0 { (planned - done) as f64 / rate } else { 0.0 };
                say(&format!(
                    "  frame {done}/{planned}  ({} elapsed, {} left, {rate:.2} fps)",
                    fmt_hms(elapsed),
                    fmt_hms(eta)
                ));
            }
        }
        // Close the queue and wait for the encoder pool to drain the remaining frames.
        drop(enc_tx);
        for h in encoders {
            let _ = h.join();
        }
        if let Some(e) = enc_err.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return Err(e);
        }
        let render_secs = started.elapsed().as_secs_f64();
        if canceled {
            return Ok(format!(
                "Canceled after {} → {} (existing frames left in place).",
                fmt_hms(render_secs),
                out_dir.display()
            ));
        }
        say(&format!(
            "Rendered {planned} frame(s) in {} → {}",
            fmt_hms(render_secs),
            out_dir.display()
        ));
        let (built, found) = export_cache.pipeline_counts();
        crate::diag::log_line("render", &format!("tour exports: {built} pipeline(s) built, {found} found kept"));
        if deep_state.as_ref().is_some_and(|d| d.is_some()) {
            say(&format!(
                "references: {refs_reused} frame(s) reused {}; {refs_own} took one of their own",
                if chained { "a deeper frame's" } else { "the deepest frame's" }
            ));
        }

        Ok(assemble_mp4(&out_dir, &prefix, fps, mp4.as_deref()))
        })();
        // One writer, every exit path: the marker can never be stale-by-omission.
        match &render_result {
            Ok(m) if m.starts_with("Canceled") => write_render_status(&out_dir, "canceled"),
            Ok(_) => write_render_status(&out_dir, "complete"),
            Err(e) => write_render_status(&out_dir, &format!("failed: {e}")),
        }
        render_result
    }

    /// Advance the active camera tour by one frame; drives the view and, for a
    /// benchmark, samples performance. Returns true while still playing.
    pub(crate) fn advance_playback(&mut self, ctx: &egui::Context) -> bool {
        let now = ctx.input(|i| i.time);
        match self.advance_playback_core(now) {
            PlaybackTick::Idle => false,
            PlaybackTick::Playing => true,
            PlaybackTick::Finished(Some(name)) => {
                self.set_toast(tr!(script_finished, name = name.as_str()), ctx);
                false
            }
            PlaybackTick::Finished(None) => false, // benchmark → report dialog already queued
            PlaybackTick::Ended => false, // player still up, clock stopped — no repaint
        }
    }

    /// Ctx-free core of [`advance_playback`] — also driven headless (real wall-clock `now`) by the
    /// `--divetest` harness, so the harness exercises the IDENTICAL playback machinery (pipeline
    /// pacer, camera sampling, reference lookahead, perf capture) the GUI runs.
    pub(crate) fn advance_playback_core(&mut self, now: f64) -> PlaybackTick {
        let Some(mut pb) = self.playback.take() else {
            return PlaybackTick::Idle;
        };
        // Fresh tour → no leftover lookahead state from a previous run may install into it.
        if !pb.started {
            pb.started = true;
            self.ref_prefetch.clear();
            self.hold_prefetch.clear();
        }
        // Pipeline-paced clock: at extreme depth the async reference rebuild can fall behind a fast
        // dive (a fresh `best_reference` costs seconds past ~1e400×) — the screen then reprojects an
        // ever-staler frame, which magnifies into a monocolor blur. `last_depth_lag` (octaves the
        // view has zoomed past the cached BLA's validity, from `build_params`) is exactly that
        // "pipeline is behind" signal, so DILATE the tour clock by it: lag ≤ LO plays real-time,
        // ≥ HI fully holds (just under the mode-2 stale-reference spin/freeze threshold ≈ 3), and
        // in between the dive proportionally slows. The image stays sharp; the dive takes longer.
        // Shallow tours (and the built-in benchmark, ≤ 1e12×) sit at lag ≈ 0–1.1 → untouched.
        {
            let dt = pb.last_now.map_or(0.0, |t| (now - t).max(0.0));
            pb.last_now = Some(now);
            let lag = self.ref_cache.iter().map(|c| c.last_depth_lag).fold(0.0, f64::max);
            let mut hold = if pb.pace == Pace::Realtime {
                0.0 // the wall clock IS the measurement — never dilate
            } else {
                ((lag - crate::PACE_LAG_LO) / (crate::PACE_LAG_HI - crate::PACE_LAG_LO)).clamp(0.0, 1.0)
            };
            // `Settled` pacing: at a hold, stop the clock outright until the view has resolved.
            // The lag-based dilation above only reacts to the REFERENCE pipeline falling behind;
            // it says nothing about whether the picture is finished. At depth the adaptive
            // iteration budget needs several settled frames to climb to what the field needs —
            // far more than a 3-second hold of wall clock — so without this the tour walks past
            // its own destination while the screen is still starved (black).
            if pb.pace == Pace::Settled && dt > 0.0 {
                let (holding, kf) = pb.holding_at(pb.cur_t);
                if pb.settle_kf != kf {
                    pb.settle_kf = kf;
                    pb.settle_waited = 0.0;
                }
                // A view that has stopped changing entirely — settled, nothing in flight, no new
                // counter reading — is finished, and "no reading" is how a settled view that needs
                // no re-iterate looks. But that is also how a view looks in the instant after the
                // camera arrives, before the work it needs has even been requested, so only
                // conclude it after a grace period. Without this, an ordinary shallow view (which
                // never re-iterates once settled) waits out the entire timeout: measured, the
                // 1.33× home view sat for the full 90 s while already matching an offline render.
                const SETTLE_GRACE: f64 = 1.5;
                let idle = pb.settle_waited > SETTLE_GRACE && self.view_idle(0);
                if holding
                    && !idle
                    && !self.view_resolved(0)
                    && pb.settle_waited < pb.settle_timeout
                {
                    pb.settle_waited += dt;
                    hold = 1.0;
                }
            }
            // A hold whose OWN prefetched reference is still in flight is about to sharpen —
            // hold the clock for it (any pace but Realtime). The lag dilation above cannot see
            // this case: `last_depth_lag` tracks BLA validity, not "the reference is still an
            // ask short of this hold's budget". Without it the clock walks through the hold,
            // the entry expires with its window mid-build, the finished orbit is discarded, and
            // the viewer (and the livetest checkpoint) gets the PREVIOUS ask's clamped render —
            // the intermittent hold-e72 failure. Crucially this also RESETS the give-up latch
            // below: a deep glide legitimately accumulates more than `settle_timeout` of
            // lag-dilated clock-hold, so `pace_released` is often already latched by the time
            // the clock reaches the hold — and a latched release would force `hold` back to 0
            // and override this wait (measured: exactly the e72 failure mode). An in-flight
            // build for THIS hold is the progress evidence the beta.42 give-up lacked, so the
            // stall clock restarts. Bounded on its own terms: a dead worker culls the entry on
            // the next poll, and `hold_ref_waited` caps the wait at 6× `settle_timeout` (a deep
            // extension legitimately needs tens of seconds) — past that, the normal give-up
            // machinery resumes from zero.
            let hold_ref_inflight = pb.pace != Pace::Realtime
                && dt > 0.0
                && pb.holding_at(pb.cur_t).0
                && self.hold_prefetch_pending_for(pb.cur_t);
            if hold_ref_inflight && pb.hold_ref_waited <= pb.settle_timeout * 6.0 {
                pb.hold_ref_waited += dt;
                hold = 1.0;
                pb.pace_waited = 0.0;
                pb.pace_released = false;
            } else if !hold_ref_inflight {
                pb.hold_ref_waited = 0.0;
            }
            // A view waiting for its shaders shows none of the tour yet (`render::shader_wait`), and may
            // for a minute: the clock stands still until they are built, whatever its patience.
            let shaders = self.waiting_for_shaders(0) || (self.dual && self.waiting_for_shaders(1));
            if pb.pace != Pace::Realtime && shaders {
                hold = 1.0;
                pb.pace_waited = 0.0;
                pb.pace_released = false;
            }
            // FINAL BACKSTOP, over every reason the clock can be held. `settle_timeout` bounds the
            // settled-hold branch above, but the lag dilation had no bound at all: at a view whose
            // reference the freeze guard refuses, no new reference ever installs, so the BLA never
            // refreshes, `last_depth_lag` never falls, and `hold` stays 1.0 for the rest of time —
            // measured in the field as the grand tour stopping dead at 3:35 with the renderer still
            // busy. Whatever the pipeline is waiting for, a tour that has been fully stopped for
            // `settle_timeout` gives up waiting and moves on: a blurry frame that keeps playing is
            // strictly better than a tour that never reaches its end. Releasing only clears the
            // dilation — the renderer keeps working, so the view still sharpens if it can.
            // The release is STICKY until the pipeline genuinely recovers. Releasing for a single
            // frame and then re-arming the timer would just make the stall a duty cycle — 15 s
            // stopped, one frame of progress, 15 s stopped — which is a hang with extra steps.
            if hold > 0.5 {
                if !pb.pace_released {
                    pb.pace_waited += dt;
                    pb.pace_released = pb.pace_waited > pb.settle_timeout;
                }
            } else {
                pb.pace_waited = 0.0;
                pb.pace_released = false; // caught up — normal pacing resumes
            }
            if pb.pace_released {
                hold = 0.0;
            }
            pb.paced_hold = hold;
            // Advance the clock. `1 - hold` is the pacer's dilation (0 = fully stopped while the
            // renderer catches up), `speed` and `paused` are the user's transport. At speed 1 with
            // no hold this is exactly the old wall-clock behavior, so tour durations and the
            // `--divetest` timings are unchanged.
            let live = if pb.paused || pb.finished { 0.0 } else { dt * pb.speed };
            let step = live * (1.0 - hold);
            pb.cur_t += step;
            // The wall-clock ghost ignores the pacer's `hold`, so it runs ahead exactly by the
            // dilation. Clamp to the tour end — a ghost past the finish just pins at the end tick.
            pb.wall_t = (pb.wall_t + live).min(pb.total);
            if pb.loop_ && pb.total > 0.0 && pb.cur_t >= pb.total {
                pb.cur_t = 0.0;
                pb.wall_t = 0.0;
            }
        }
        // Only the FIRST tick past the end ends the tour. Afterwards the player stays up with the
        // clock parked, so this must not re-fire the toast (or re-queue a benchmark report) on
        // every frame.
        let just_finished = !pb.loop_ && !pb.finished && pb.cur_t >= pb.total;
        let e = pb.cur_t.clamp(0.0, pb.total);
        pb.cur_t = e;
        let s = pb.sample(e);
        self.install_tour_formula(&s);
        self.install_tour_masses(&s);
        if s.fractal != self.fractal || s.julia != self.julia_mode {
            self.fractal = s.fractal;
            self.julia_mode = s.julia && s.fractal.supports_julia();
            self.invalidate_refs();
        }
        // Discrete overlays (dual view, Julia pin, orbits). A family with no Julia set has no dual
        // view, whatever an earlier keyframe said.
        let dual = s.dual && s.fractal.supports_julia();
        if self.dual != dual {
            self.dual = dual;
            self.invalidate_refs();
        }
        if s.fractal == FractalKind::LSystem {
            self.apply_tour_lsystem(&s.ls);
        }
        // The panel split is presentation, not geometry: each panel re-lays-out at its new width
        // and re-renders, but neither viewport's center or zoom changes, so this must NOT
        // invalidate references (that would rebuild a deep Mandelbrot orbit every frame of a
        // sliding divider). The resize path already re-sizes the panels' textures.
        if let Some(sp) = s.dual_split {
            self.dual_split = sp;
        }
        if let Some(c) = s.julia_c {
            if self.julia_c != c {
                self.julia_c = c;
                self.ref_cache[1].ref_pt = None; // Julia parameter changed
            }
            self.julia_pin = Some(c); // hold it (don't let cursor hover override)
        }
        self.anim.show_orbits = s.orbits;
        self.anim.tour_orbit = s.orbit;
        self.anim.tour_orbit_look = s.orbit_look;
        // Minimap is script-driven during a tour (a navigation aid while the script pans between
        // locations); the viewer's own toggle is in `PlaybackRestore`, so this never leaks past
        // the tour's end. Offline renders never reach this path.
        self.dialogs.minimap = s.minimap;
        self.mass_play.tour_markers = s.mass_markers;
        self.mass_play.tour_grid = s.mass_grid;
        self.mass_play.tour_trails = s.mass_trails;
        // The Julia pane framed as the script says (format 12): moved as a pan or a zoom of it moves it,
        // the dual view's own pane at its own size. Unstated, the viewer's framing stays.
        if let Some(v) = &s.julia_view {
            v.frame(&mut self.julia_viewport);
        }
        // Per-keyframe iteration budget + palette (restored when the tour ends).
        self.apply_sampled_settings(&s);
        // log2 path so playback stays exact past f64's 1e308× ceiling.
        s.turn(&mut self.viewport);
        self.viewport.set_center_log2mag(s.cx, s.cy, s.logmag / std::f64::consts::LN_2);
        // Only a MOVING camera counts as interaction. Stamping every playback tick kept the view
        // permanently "interacting", which is right for a glide (cheap moving path, reprojection)
        // but wrong for a HOLD: the adaptive iteration budget only measures and adapts on SETTLED
        // frames, so a tour could never raise its budget and starved deep views stayed black for
        // the whole hold — while the same view resolves the moment a human stops touching it.
        let (holding_now, hold_kf) = pb.holding_at(e);
        if !holding_now {
            self.pointer.settle_t = [now; 2];
        }
        // ⭐e72 (TODO.md): a settled deep hold runs the MOTION reference cap, which means the view
        // still reports `interacting` — i.e. `settle_t` is being stamped when this says it should
        // not be, or `holding_at` disagrees with the hold the checkpoint is sampling. Trace the
        // TRANSITIONS (not every tick) so the hold's own boundary is visible against the caps.
        if crate::diag::trace_on("ref") {
            use std::sync::atomic::{AtomicBool, Ordering};
            static LAST_HOLDING: AtomicBool = AtomicBool::new(false);
            if LAST_HOLDING.swap(holding_now, Ordering::Relaxed) != holding_now {
                crate::diag::trace(
                    "ref",
                    format!(
                        "playback holding={holding_now} kf={} (\"{}\") e={e:.2} paced_hold={:.2} \
                         since_settle={:.2}s",
                        hold_kf,
                        pb.kfs.get(hold_kf).map(|k| k.id.as_str()).unwrap_or("?"),
                        pb.paced_hold,
                        now - self.pointer.settle_t[0],
                    ),
                );
            }
        }
        // Reference LOOKAHEAD: the script knows where the camera is going — build the reference the
        // dive is about to need on idle cores, and install it as the dive arrives (render.rs).
        self.playback_ref_prefetch(&pb, e);
        // FRACTADYNE_PERF=1: one JSONL record per playback frame — tour time, depth, and the
        // PREVIOUS frame's cost (what `Perf` maintains). Offline analysis of the frame-time
        // distribution/periodicity pins live judder mechanisms (e.g. "every ~150 ms a 2-3 vsync
        // spike" = the real-refresh hitch) that aggregate stats hide.
        if crate::diag::perf_on() {
            crate::diag::perf_jsonl(&format!(
                "\"kind\":\"live\",\"e\":{e:.3},\"l2\":{:.1},\"frame_ms\":{:.2},\"cpu_ms\":{:.2},\"lag\":{:.2}",
                s.logmag / std::f64::consts::LN_2,
                self.perf.frame_ms,
                self.perf.cpu_ms,
                self.ref_cache[0].last_depth_lag,
            ));
        }

        // Benchmark sampling (skip warm-up frames).
        if let Some(b) = pb.bench.as_mut() {
            if b.warmup_left > 0 {
                b.warmup_left -= 1;
            } else if self.perf.frame_ms > 0.0 {
                b.frames += 1;
                b.sum_frame_ms += self.perf.frame_ms;
                b.sum_cpu_ms += self.perf.cpu_ms;
                let fps = 1000.0 / self.perf.frame_ms;
                b.min_fps = b.min_fps.min(fps);
                b.max_fps = b.max_fps.max(fps);
                let (ws, peak) = process_memory();
                b.peak_ram = b.peak_ram.max(peak).max(ws);
                b.sum_ram += ws;
            }
        }

        if just_finished {
            if let Some(b) = pb.bench.take() {
                // A benchmark run OWNS the session while it plays and reports through a dialog;
                // there is nothing to scrub back into, so it still tears down. `pb` is already out
                // of `self.playback`, so this only hands the viewer's settings back.
                self.stop_playback();
                self.bench.report = Some(self.format_bench(&pb, &b));
                self.dialogs.bench_open = true;
                return PlaybackTick::Finished(None); // report dialog carries the outcome
            }
            // A script parks at its final keyframe with the player still up (see `Playback::
            // finished`). The viewer's own iteration budget and coloring are handed back when they
            // close it, not here — restoring them now would recolor the frame they are looking at.
            pb.finished = true;
            pb.paused = true;
            let name = pb.name.clone();
            self.playback = Some(pb);
            return PlaybackTick::Finished(Some(name));
        }
        let ended = pb.finished;
        self.playback = Some(pb);
        if ended {
            PlaybackTick::Ended
        } else {
            PlaybackTick::Playing
        }
    }

    /// Build a human-readable benchmark report.
    /// The bignum engine that built the reference orbits, as a report line. Both benchmark
    /// reports print it: they share an `avg CPU` figure that the accelerated build changes
    /// by 2.5-6.4x, so a report that does not name the engine cannot be compared with
    /// another one. Reports what actually RAN rather than what was selected, and names the
    /// linked MPFR/GMP versions only on a build where there is a choice to disambiguate.
    fn arithmetic_line() -> String {
        let arith = fractadyne_core::backend_status_line();
        if fractadyne_core::BACKEND_NAMES.len() > 1 {
            format!("arithmetic {arith}   (build: {})", fractadyne_core::built_in_backends())
        } else {
            format!("arithmetic {arith}")
        }
    }

    pub(crate) fn format_bench(&self, pb: &Playback, b: &Bench) -> String {
        let f = b.frames.max(1) as f64;
        let avg_frame = b.sum_frame_ms / f;
        let avg_fps = if avg_frame > 0.0 { 1000.0 / avg_frame } else { 0.0 };
        let avg_cpu = b.sum_cpu_ms / f;
        let avg_gpu = (b.sum_frame_ms - b.sum_cpu_ms).max(0.0) / f;
        let avg_ram = b.sum_ram / b.frames.max(1);
        let mb = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
        let si = &self.sysinfo;
        let cache = if si.l3_kb > 0 {
            format!("L2 {} KB · L3 {} MB", si.l2_kb, si.l3_kb / 1024)
        } else if si.l2_kb > 0 {
            format!("L2 {} KB", si.l2_kb)
        } else {
            "—".to_string()
        };
        let vram = if si.vram_mb > 0 {
            format!("{} MB", si.vram_mb)
        } else {
            "—".to_string()
        };
        format!(
            "Fractadyne benchmark — {tour}\n\
             version    v{ver}\n\
             {arith}\n\
             date       {date}\n\
             cpu        {cpu}\n\
             cores      {phys} physical / {logi} logical\n\
             cache      {cache}\n\
             gpu        {gpu}\n\
             vram       {vram}\n\
             frames     {frames}  over {dur:.0}s\n\
             ----------------------------------------\n\
             avg FPS    {afps:8.1}\n\
             min FPS    {minf:8.1}\n\
             max FPS    {maxf:8.1}\n\
             avg frame  {aframe:8.2} ms\n\
             avg CPU    {acpu:8.2} ms\n\
             avg GPU    {agpu:8.2} ms   (frame − cpu)\n\
             avg RAM    {aram:8.1} MB\n\
             peak RAM   {pram:8.1} MB\n\
             ----------------------------------------\n\
             score      {score:8.0}   (avg FPS × 100)",
            tour = pb.name,
            ver = version_string(),
            arith = Self::arithmetic_line(),
            date = now_utc_string(),
            cpu = if si.cpu.is_empty() { "—" } else { &si.cpu },
            phys = si.physical,
            logi = si.logical,
            cache = cache,
            gpu = self.gpu_name,
            vram = vram,
            frames = b.frames,
            dur = pb.total,
            afps = avg_fps,
            minf = if b.min_fps.is_finite() { b.min_fps } else { 0.0 },
            maxf = b.max_fps,
            aframe = avg_frame,
            acpu = avg_cpu,
            agpu = avg_gpu,
            aram = mb(avg_ram),
            pram = mb(b.peak_ram),
            score = avg_fps * 100.0,
        )
    }
}

// ============================================================================
// Standardized benchmark — pins every render setting so a score is comparable
// across machines, regardless of window size or the user's current settings.
// ============================================================================

/// Fixed output resolutions offered for the standardized benchmark. These render
/// **offscreen** (via the export/tiling path), so 4K/5K work even on a smaller monitor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BenchRes {
    P720,
    P1080,
    P4K,
    W5K2K,
}

impl BenchRes {
    pub(crate) const ALL: [BenchRes; 4] =
        [BenchRes::P720, BenchRes::P1080, BenchRes::P4K, BenchRes::W5K2K];

    pub(crate) fn dims(self) -> (u32, u32) {
        match self {
            BenchRes::P720 => (1280, 720),
            BenchRes::P1080 => (1920, 1080),
            BenchRes::P4K => (3840, 2160),
            BenchRes::W5K2K => (5120, 2160),
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            BenchRes::P720 => "720p (1280×720)",
            BenchRes::P1080 => "1080p (1920×1080)",
            BenchRes::P4K => "4K (3840×2160)",
            BenchRes::W5K2K => "5K×2K (5120×2160)",
        }
    }

    /// Parse a CLI token (`720p` / `1080p` / `4k` / `5k` …, case-insensitive).
    pub(crate) fn from_token(s: &str) -> Option<BenchRes> {
        match s.trim().to_ascii_lowercase().as_str() {
            "720" | "720p" | "hd" => Some(BenchRes::P720),
            "1080" | "1080p" | "fhd" => Some(BenchRes::P1080),
            "4k" | "2160" | "2160p" | "uhd" => Some(BenchRes::P4K),
            "5k" | "5kx2k" | "5k2k" => Some(BenchRes::W5K2K),
            _ => None,
        }
    }
}

/// Canonical settings the standardized benchmark pins (so the score means the same on
/// every machine). Recorded verbatim in the report.
pub(crate) const STD_AA: u32 = 2; // 2×2 supersampling

pub(crate) const STD_FRAMES: u32 = 60; // frames rendered along the fixed dive

/// Standard dive: 1 -> 1e32x. Every preset crosses [`crate::PERT_FE_THRESHOLD`] (1e28) on
/// purpose, because for a long time none did. Standard was 1 -> 1e12x and Ultra 1 -> 1e28x,
/// and measured at 720p their splits were 20/40/0 and 9/51/0 direct/df32/floatexp: Ultra's
/// endpoint WAS the threshold and computing it through `exp2` landed a hair below, so not
/// one floatexp frame was rendered by either. Since `bla_eligible` gates on floatexp, BLA
/// had never executed in a benchmark whose fixed-settings block prints "BLA on". At 1e32x
/// the split is 8 / 44 / 8 - the shallowest dive that still measures the deep path.
pub(crate) const STD_ZOOM_LOG10: f64 = 32.0;

/// Ultra-deep dive: 1 -> 1e48x, splitting 5 / 30 / 25. The endpoint is derived rather than
/// chosen: for a 60-frame geometric dive the direct edge sits at 4/Z of the range and the
/// floatexp edge at 28/Z, so Z = 48 buys real time in each regime rather than a token frame
/// at the boundary.
pub(crate) const STD_ZOOM_LOG10_ULTRA: f64 = 48.0;

/// The dive center for every preset: corpus location `35-field-dive-1p47e77`, a field
/// location from a real dive rather than a synthetic point. 116 digits against a 1e48
/// endpoint - about 29 decades of margin, so the deepest frames land on structure instead
/// of precision noise. This REPLACED the 33-digit Seahorse Valley point the shallow presets
/// used: 33 digits is sub-pixel only to ~1e30x, so no dive centered there could render a
/// meaningful floatexp frame at all. Scores from before that change are not comparable
/// with scores after it, which is why the report names the dive site.
const STD_CX: &str = "3.5634774601304382214593134944855658665333542382319826904819524052878394297711653798870071071230880055625454711405583e-1";

const STD_CY: &str = "6.5517219785957047867473526044384060240158237433104919183695119307267363068091251654291035030800580107809850539974573e-1";

/// Dive depth for the standardized benchmark. Deeper endpoints exercise the deep-zoom path
/// (perturbation reference, series skip, BLA) far harder than the shallow default.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BenchDepth {
    Standard,
    Ultra,
}

impl BenchDepth {
    pub(crate) const ALL: [BenchDepth; 2] = [BenchDepth::Standard, BenchDepth::Ultra];

    /// log10 of the final magnification the fixed 60-frame dive reaches.
    pub(crate) fn zoom_log10(self) -> f64 {
        match self {
            BenchDepth::Standard => STD_ZOOM_LOG10,
            BenchDepth::Ultra => STD_ZOOM_LOG10_ULTRA,
        }
    }

    /// The depth in English, as the command line and the benchmark report name it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            BenchDepth::Standard => "Standard (1e32×)",
            BenchDepth::Ultra => "Ultra deep (1e48×)",
        }
    }

    /// The same in the language in use, for the benchmark window.
    pub(crate) fn ui_label(self) -> String {
        match self {
            BenchDepth::Standard => tr!(bench_depth_standard, zoom = "1e32"),
            BenchDepth::Ultra => tr!(bench_depth_ultra, zoom = "1e48"),
        }
    }

    /// The dive center and the name of the place. One center serves every preset now, but
    /// this stays a per-depth lookup: a center is only usable to the depth its digit count
    /// supports, so a future deeper preset must be able to bring its own.
    pub(crate) fn center(self) -> (&'static str, &'static str, &'static str) {
        match self {
            BenchDepth::Standard | BenchDepth::Ultra => (STD_CX, STD_CY, "field dive"),
        }
    }

    /// Parse a CLI token (`standard` / `ultra` / `deep` …, case-insensitive).
    pub(crate) fn from_token(s: &str) -> Option<BenchDepth> {
        match s.trim().to_ascii_lowercase().as_str() {
            "standard" | "std" | "shallow" | "32" | "1e32" => Some(BenchDepth::Standard),
            // `all` / `1e48` kept: they named the third preset that Ultra absorbed. The old
            // `12` / `1e28` tokens are deliberately NOT aliased - no dive lands there any
            // more, and silently redirecting them would let an old command line report a
            // different workload under a familiar name.
            "ultra" | "deep" | "ultradeep" | "ultra-deep" | "all" | "all-regimes"
            | "allregimes" | "regimes" | "48" | "1e48" => Some(BenchDepth::Ultra),
            _ => None,
        }
    }
}

/// The subset of app render settings the standardized benchmark overrides, saved so the
/// live view is restored untouched afterward.
pub(crate) struct BenchSnapshot {
    fractal: FractalKind,
    julia_mode: bool,
    dual: bool,
    color_method: crate::ColorMethod,
    auto_iter: bool,
    aa: u32,
    series_approx: bool,
    use_bla: bool,
    glitch_correct: bool,
    palette_idx: usize,
    use_binary: bool,
    use_duotone: bool,
    use_custom_palette: bool,
}

/// Totals for one arithmetic regime within a pass. The dive crosses every regime it is deep
/// enough to reach, so a single averaged FPS is a blend of three very different workloads -
/// which is precisely what a reader wants separated.
#[derive(Clone, Copy, Default)]
pub(crate) struct RegimeAcc {
    frames: u32,
    frame_ms: f64,
    cpu_ms: f64,
}

/// Report order: shallowest first, matching the direction the dive travels.
const REGIME_NAMES: [&str; 3] = ["direct", "df32", "floatexp"];

/// Index into the per-regime accumulators for the mode a frame at `mag` renders in. Uses
/// [`crate::RenderMode::select`] itself rather than re-stating its thresholds, so the report
/// cannot drift from what the renderer actually did.
fn regime_index(mag: f64) -> usize {
    let mode = crate::RenderMode::select(true, false, mag);
    if mode.is_direct() {
        0
    } else if mode.is_floatexp() {
        2
    } else {
        1
    }
}

/// A running standardized benchmark (one or more passes; >1 = burn-in). Driven one dive-frame at
/// a time from `update()` so the window stays responsive (spinner animates, cancellable) rather
/// than blocking the whole event loop for a multi-second pass.
pub(crate) struct StdBench {
    pub(crate) res: BenchRes,
    pub(crate) passes_total: u32,
    pub(crate) passes_done: u32,
    /// Average FPS of each completed pass (burn-in stability / thermal trend).
    pub(crate) pass_fps: Vec<f64>,
    /// Per-frame stats of the most recent completed pass (for the detailed report).
    last: Option<Bench>,
    snapshot: BenchSnapshot,
    /// Fixed dive center (parsed once).
    cx: fractadyne_core::BigFloat,
    cy: fractadyne_core::BigFloat,
    /// Frame cursor within the current pass: `-1` = warm-up (uncounted), `0..STD_FRAMES` = dive.
    frame_in_pass: i32,
    /// Accumulator for the in-progress pass (`None` between passes → next step starts a fresh one).
    cur: Option<Bench>,
    /// log10 of the dive's final magnification (depth preset — 1e32× standard, 1e48× ultra).
    zoom_log10: f64,
    /// Name of the dive center, for the report (it follows the depth).
    site: &'static str,
    /// Per-regime totals: in progress, then the last completed pass.
    cur_regimes: [RegimeAcc; 3],
    last_regimes: [RegimeAcc; 3],
}

impl StdBench {
    /// Consume the run, yielding the saved settings so the caller can restore the live view.
    pub(crate) fn take_snapshot(self) -> BenchSnapshot {
        self.snapshot
    }

    /// Progress within the current pass as `(dive_frames_done, total)` for the UI (warm-up → 0).
    pub(crate) fn frame_progress(&self) -> (u32, u32) {
        (self.frame_in_pass.max(0) as u32, STD_FRAMES.max(2))
    }
}

impl FractadyneApp {
    /// Begin a standardized benchmark (`passes` ≥ 2 ⇒ burn-in). Snapshots the live settings,
    /// pins the canonical ones, and returns the run state to drive pass-by-pass.
    pub(crate) fn begin_standard_bench(
        &mut self,
        res: BenchRes,
        passes: u32,
        depth: BenchDepth,
    ) -> StdBench {
        let snapshot = BenchSnapshot {
            fractal: self.fractal,
            julia_mode: self.julia_mode,
            dual: self.dual,
            color_method: self.coloring.color_method,
            auto_iter: self.render_cfg.auto_iter,
            aa: self.render_cfg.aa,
            series_approx: self.render_cfg.series_approx,
            use_bla: self.render_cfg.use_bla,
            glitch_correct: self.render_cfg.glitch_correct,
            palette_idx: self.coloring.palette_idx,
            use_binary: self.coloring.use_binary,
            use_duotone: self.coloring.use_duotone,
            use_custom_palette: self.coloring.use_custom_palette,
        };
        // Pin the canonical configuration.
        self.set_fractal(FractalKind::Mandelbrot);
        self.julia_mode = false;
        self.dual = false;
        self.coloring.color_method = crate::ColorMethod::Smooth; // smooth
        self.render_cfg.auto_iter = true; // depth-appropriate, deterministic per depth
        self.render_cfg.aa = STD_AA;
        self.render_cfg.series_approx = true;
        self.render_cfg.use_bla = true;
        self.render_cfg.glitch_correct = false; // data-dependent cost → off for a deterministic timing
        self.coloring.palette_idx = 0; // Ember
        self.coloring.use_binary = false;
        self.coloring.use_duotone = false;
        self.coloring.use_custom_palette = false;
        self.invalidate_refs();
        // A center that failed to parse would silently dive somewhere else and still print a
        // full report, so `centres_parse_to_full_precision` holds every preset to its digits.
        let (cx_s, cy_s, site) = depth.center();
        let cx = fractadyne_core::parse_bf(cx_s)
            .unwrap_or_else(|| fractadyne_core::BigFloat::from_f64(-0.5, 64));
        let cy = fractadyne_core::parse_bf(cy_s)
            .unwrap_or_else(|| fractadyne_core::BigFloat::from_f64(0.0, 64));
        StdBench {
            res,
            passes_total: passes.clamp(1, 500),
            passes_done: 0,
            pass_fps: Vec::new(),
            last: None,
            snapshot,
            cx,
            cy,
            frame_in_pass: -1,
            cur: None,
            zoom_log10: depth.zoom_log10(),
            site,
            cur_regimes: [RegimeAcc::default(); 3],
            last_regimes: [RegimeAcc::default(); 3],
        }
    }

    /// Install the custom formula a tour frame shows, as Apply would — only when it, or a value of
    /// its parameters, differs from what is installed; references built for another are dropped.
    /// Nothing to do for a frame of a built-in family. In a tour whose values glide, new values of the
    /// formula installed are a slider drag's: a new one comes on every frame
    /// (`drop_other_values_refs`).
    pub(crate) fn install_tour_formula(&mut self, s: &Sampled) {
        let Some(c) = &s.custom else { return };
        // The text and, where it is sliced, what it tilts: another module is another formula.
        let same_text = self.custom.as_ref().is_some_and(|cur| cur.source == c.source && cur.shader.key == c.shader.key);
        if same_text && self.custom.as_ref().is_some_and(|cur| cur.shader.picture == c.shader.picture) {
            return;
        }
        crate::calibration::set_custom_factor(c.shader.cost_factor);
        self.custom = Some(c.clone());
        if same_text && s.values_glide {
            self.drop_other_values_refs();
        } else {
            self.invalidate_refs();
        }
    }

    /// Put on the masses a tour frame shows (format 7, design/masses.md §15), none where it has none.
    /// Every reference is held to them (`custom_reference_key`), so one built for others is dropped
    /// before the frame draws, as a slider drag's values are.
    pub(crate) fn install_tour_masses(&mut self, s: &Sampled) {
        if self.masses != s.masses {
            self.masses = s.masses.clone();
            self.drop_other_values_refs();
        }
    }

    /// Restore the live settings a standardized benchmark overrode.
    pub(crate) fn restore_from_bench(&mut self, s: BenchSnapshot) {
        self.set_fractal(s.fractal);
        self.julia_mode = s.julia_mode;
        self.dual = s.dual;
        self.coloring.color_method = s.color_method;
        self.render_cfg.auto_iter = s.auto_iter;
        self.render_cfg.aa = s.aa;
        self.render_cfg.series_approx = s.series_approx;
        self.render_cfg.use_bla = s.use_bla;
        self.render_cfg.glitch_correct = s.glitch_correct;
        self.coloring.palette_idx = s.palette_idx;
        self.coloring.use_binary = s.use_binary;
        self.coloring.use_duotone = s.use_duotone;
        self.coloring.use_custom_palette = s.use_custom_palette;
        self.invalidate_refs();
    }

    /// Render one offscreen frame of the standardized dive at `dims`/`log2mag`, returning the
    /// sampled CPU (reference build) + GPU (full offscreen render) time in ms. Blocks only for the
    /// single frame (like one export), so callers can advance the dive a frame per event loop tick.
    fn render_std_frame(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        dims: (u32, u32),
        cx: &fractadyne_core::BigFloat,
        cy: &fractadyne_core::BigFloat,
        log2mag: f64,
    ) -> (f64, f64) {
        use std::sync::atomic::{AtomicBool, AtomicU32};
        use std::time::Instant;
        let (w, h) = dims;
        let progress = AtomicU32::new(0);
        let cancel = AtomicBool::new(false);
        let mut vp = fractadyne_core::Viewport::new(w as f64, h as f64);
        vp.set_center_log2mag(cx.clone(), cy.clone(), log2mag);
        let center_bf = [vp.center_x.clone(), vp.center_y.clone()];
        let center = vp.center_f64();
        let span = vp.complex_span_fe();
        let mag = vp.magnification();
        let l2 = vp.log2_magnification();
        let eff_iter = vp.recommended_max_iter(self.render_cfg.max_iter);
        let t = Instant::now();
        let params = self.build_params(
            center_bf, center, span, mag, l2, self.fractal, false, eff_iter, false, STD_AA,
            [w, h], 0, None,
        );
        let build_ms = t.elapsed().as_secs_f64() * 1000.0;
        let req = crate::render::params_to_request(&params);
        let t = Instant::now();
        let _ = fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel);
        let gpu_ms = t.elapsed().as_secs_f64() * 1000.0;
        (build_ms, gpu_ms)
    }

    /// Advance an in-flight standardized benchmark by exactly one dive-frame (or the uncounted
    /// warm-up frame at a pass boundary). Returns `true` only once every pass is complete (so the
    /// caller can build the report and restore state); `false` means more frames remain.
    pub(crate) fn step_std_bench(
        &mut self,
        run: &mut StdBench,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> bool {
        const LOG2_10: f64 = std::f64::consts::LOG2_10;
        let dims = run.res.dims();
        let frames = STD_FRAMES.max(2) as i32;

        // Start a fresh pass from a cold reference cache when none is in flight.
        if run.cur.is_none() {
            self.invalidate_refs();
            let mut b = Bench::new();
            b.warmup_left = 0; // explicit warm-up frame below instead
            run.cur = Some(b);
            run.cur_regimes = [RegimeAcc::default(); 3];
            run.frame_in_pass = -1;
        }

        if run.frame_in_pass < 0 {
            // Warm-up frame (shader/pipeline compile, first upload) — not counted.
            let (cx, cy) = (run.cx.clone(), run.cy.clone());
            let _ = self.render_std_frame(device, queue, dims, &cx, &cy, 0.0);
            run.frame_in_pass = 0;
            return false;
        }

        // One counted dive frame.
        let i = run.frame_in_pass;
        let frac = i as f64 / (frames - 1) as f64;
        let log2mag = frac * run.zoom_log10 * LOG2_10;
        let (cx, cy) = (run.cx.clone(), run.cy.clone());
        let (build_ms, gpu_ms) = self.render_std_frame(device, queue, dims, &cx, &cy, log2mag);
        let (ws, peak) = process_memory();
        {
            let b = run.cur.as_mut().unwrap();
            let frame_ms = build_ms + gpu_ms;
            // `log2mag` is what the frame was actually rendered at, so the regime is derived
            // from the same number the renderer used rather than from the frame index.
            let r = &mut run.cur_regimes[regime_index(log2mag.exp2())];
            r.frames += 1;
            r.frame_ms += frame_ms;
            r.cpu_ms += build_ms;
            b.frames += 1;
            b.sum_frame_ms += frame_ms;
            b.sum_cpu_ms += build_ms;
            if frame_ms > 0.0 {
                let fps = 1000.0 / frame_ms;
                b.min_fps = b.min_fps.min(fps);
                b.max_fps = b.max_fps.max(fps);
            }
            b.peak_ram = b.peak_ram.max(peak).max(ws);
            b.sum_ram += ws;
        }
        run.frame_in_pass += 1;
        if run.frame_in_pass < frames {
            return false; // pass still in progress
        }

        // Pass complete — record its average FPS and roll to the next pass (if any).
        let b = run.cur.take().unwrap();
        let f = b.frames.max(1) as f64;
        let avg_fps = if b.sum_frame_ms > 0.0 { 1000.0 / (b.sum_frame_ms / f) } else { 0.0 };
        run.pass_fps.push(avg_fps);
        run.last = Some(b);
        run.last_regimes = run.cur_regimes;
        run.passes_done += 1;
        run.passes_done >= run.passes_total
    }

    /// Build the human-readable standardized-benchmark report (settings block + results, plus a
    /// per-pass table when it was a burn-in run).
    pub(crate) fn format_std_bench(&self, run: &StdBench) -> String {
        let (w, h) = run.res.dims();
        let si = &self.sysinfo;
        let cache = if si.l3_kb > 0 {
            format!("L2 {} KB · L3 {} MB", si.l2_kb, si.l3_kb / 1024)
        } else if si.l2_kb > 0 {
            format!("L2 {} KB", si.l2_kb)
        } else {
            "—".to_string()
        };
        let vram = if si.vram_mb > 0 { format!("{} MB", si.vram_mb) } else { "—".to_string() };

        // Aggregate across passes.
        let fps = &run.pass_fps;
        let n = fps.len().max(1) as f64;
        let mean = fps.iter().sum::<f64>() / n;
        let pmin = fps.iter().cloned().fold(f64::INFINITY, f64::min);
        let pmax = fps.iter().cloned().fold(0.0_f64, f64::max);
        let var = fps.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
        let sd = var.sqrt();

        let b = run.last.as_ref();
        let (aframe, acpu, agpu, aram, pram) = if let Some(b) = b {
            let bf = b.frames.max(1) as f64;
            let af = b.sum_frame_ms / bf;
            let ac = b.sum_cpu_ms / bf;
            (af, ac, (b.sum_frame_ms - b.sum_cpu_ms).max(0.0) / bf, b.sum_ram as f64 / bf, b.peak_ram as f64)
        } else {
            (0.0, 0.0, 0.0, 0.0, 0.0)
        };
        let mb = |bytes: f64| bytes / (1024.0 * 1024.0);

        let mut s = String::new();
        s.push_str("Fractadyne standardized benchmark\n");
        s.push_str(&format!("version    v{}\n", version_string()));
        // Which bignum engine built the reference orbits - see `arithmetic_line`.
        s.push_str(&format!("{}\n", Self::arithmetic_line()));
        s.push_str(&format!("date       {}\n", now_utc_string()));
        s.push_str(&format!("cpu        {}\n", if si.cpu.is_empty() { "—" } else { &si.cpu }));
        s.push_str(&format!("cores      {} physical / {} logical\n", si.physical, si.logical));
        s.push_str(&format!("cache      {cache}\n"));
        s.push_str(&format!("gpu        {}\n", self.gpu_name));
        s.push_str(&format!("vram       {vram}\n"));
        s.push_str("---- fixed settings (comparable across machines) ----\n");
        s.push_str(&format!("resolution {}  ({w}×{h})\n", run.res.label()));
        s.push_str(&format!("aa (ss)    {STD_AA}x  ({}× samples/px)\n", STD_AA * STD_AA));
        s.push_str("fractal    Mandelbrot   coloring  Smooth (Ember)\n");
        s.push_str("max-iter   auto (depth-adaptive)\n");
        s.push_str("deep zoom  series-approx on · BLA on · glitch off\n");
        s.push_str(&format!(
            "dive       {} frames, 1 → 1e{:.0}× ({})\n",
            STD_FRAMES, run.zoom_log10, run.site
        ));
        s.push_str("----------------------------------------\n");
        if run.passes_total > 1 {
            s.push_str(&format!("burn-in    {} passes\n", run.passes_done));
            s.push_str(&format!("avg FPS    {mean:8.1}   (mean of passes)\n"));
            s.push_str(&format!("min FPS    {pmin:8.1}   (worst pass)\n"));
            s.push_str(&format!("max FPS    {pmax:8.1}   (best pass)\n"));
            s.push_str(&format!("std dev    {sd:8.2}   ({:.1}% — stability)\n", if mean > 0.0 { 100.0 * sd / mean } else { 0.0 }));
            if run.pass_fps.len() >= 2 {
                let first = run.pass_fps[0];
                let last = *run.pass_fps.last().unwrap();
                let drop = if first > 0.0 { 100.0 * (last - first) / first } else { 0.0 };
                s.push_str(&format!("throttle   {drop:+8.1}%  (last vs first pass)\n"));
            }
            s.push_str("----------------------------------------\n");
            s.push_str("pass   FPS\n");
            for (i, f) in run.pass_fps.iter().enumerate() {
                s.push_str(&format!("{:>4}  {:>6.1}\n", i + 1, f));
            }
            s.push_str("----------------------------------------\n");
        } else {
            s.push_str(&format!("avg FPS    {mean:8.1}\n"));
            if let Some(b) = b {
                let bmin = if b.min_fps.is_finite() { b.min_fps } else { 0.0 };
                s.push_str(&format!("min FPS    {bmin:8.1}   (deepest frames)\n"));
                s.push_str(&format!("max FPS    {:8.1}   (shallow frames)\n", b.max_fps));
            }
            s.push_str("----------------------------------------\n");
        }
        s.push_str(&format!("avg frame  {aframe:8.2} ms\n"));
        s.push_str(&format!("avg CPU    {acpu:8.2} ms   (reference build)\n"));
        s.push_str(&format!("avg GPU    {agpu:8.2} ms   (render)\n"));
        s.push_str(&format!("avg RAM    {:8.1} MB\n", mb(aram)));
        s.push_str(&format!("peak RAM   {:8.1} MB\n", mb(pram)));
        // Per-regime split. A dive deep enough to cross a boundary averages two or three
        // unlike workloads into one FPS; without this the report cannot tell you whether a
        // machine is slow at depth or slow everywhere, and cannot show that a preset never
        // entered a regime at all.
        let tot_ms: f64 = run.last_regimes.iter().map(|r| r.frame_ms).sum();
        if run.last_regimes.iter().any(|r| r.frames > 0) {
            s.push_str("----------------------------------------\n");
            s.push_str("regime     frames    avg ms    share\n");
            for (i, r) in run.last_regimes.iter().enumerate() {
                if r.frames == 0 {
                    // Naming the empty regime is the point: "floatexp 0" is the finding.
                    s.push_str(&format!("{:<10} {:>6}         -        -\n", REGIME_NAMES[i], 0));
                    continue;
                }
                let n = r.frames as f64;
                let share = if tot_ms > 0.0 { 100.0 * r.frame_ms / tot_ms } else { 0.0 };
                let bla = if i == 2 { "   (BLA)" } else { "" };
                s.push_str(&format!(
                    "{:<10} {:>6}  {:>8.2}  {:>6.1}%{}\n",
                    REGIME_NAMES[i], r.frames, r.frame_ms / n, share, bla
                ));
            }
            let cpu: f64 = run.last_regimes.iter().map(|r| r.cpu_ms).sum();
            // Only where floatexp actually ran: "0% of CPU time in floatexp frames" with no
            // floatexp frames reads as a measurement when it is arithmetic on an empty set.
            if cpu > 0.0 && run.last_regimes[2].frames > 0 {
                let deep = run.last_regimes[2].cpu_ms;
                s.push_str(&format!(
                    "reference build: {:.0}% of CPU time in floatexp frames\n",
                    100.0 * deep / cpu
                ));
            }
        }
        s.push_str("----------------------------------------\n");
        s.push_str(&format!("score      {:8.0}   (avg FPS × 100)", mean * 100.0));
        s
    }
}

#[cfg(test)]
#[path = "../tests/unit/scripting/bench_depth_tests.rs"]
mod bench_depth_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/transition_tests.rs"]
mod transition_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/caption_fade_tests.rs"]
mod caption_fade_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/formula_tests.rs"]
mod formula_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/coloring_tests.rs"]
mod coloring_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/lsystem_tests.rs"]
mod lsystem_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/trap_phase_tests.rs"]
mod trap_phase_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/keyframe_coloring_tests.rs"]
mod keyframe_coloring_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/rotate_tests.rs"]
mod rotate_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/palette_offset_tests.rs"]
mod palette_offset_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/schema_tests.rs"]
mod schema_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/masses_tests.rs"]
mod masses_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/elements_tests.rs"]
mod elements_tests;

#[cfg(test)]
#[path = "../tests/unit/scripting/framing_tests.rs"]
mod framing_tests;
