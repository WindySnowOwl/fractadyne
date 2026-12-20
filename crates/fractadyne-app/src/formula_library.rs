//! The custom-formula library: formulas saved by name in `formulas.toml` in the config dir (beside
//! the bookmarks and the gradient library), and the file format Export writes and Import reads. A
//! library file IS an export: sharing one formula is exporting a library of one, and a copy of
//! `formulas.toml` imports as it stands.
//!
//! An entry is TEXT, as typed: the step's source and each parameter's re and im. A formula's
//! identity is its text (`custom_formula.rs`), and a number stays as the user wrote it ("0.1", not
//! the double nearest it), so nothing is lost if constants are ever read more exactly than f64.
//!
//! Two things the bookmark and gradient files do not do, which a library of typed-in work needs:
//! the write is atomic (temp + rename), and a file that cannot be read is moved aside and reported
//! instead of being replaced, silently, by the next save.

use fractadyne_core::ir::parse::MAX_PARAMS;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What a formula file says it is, so Import can turn away some other TOML with a sentence.
pub(crate) const FORMAT: &str = "fractadyne-formulas";
/// The file's schema. Additive: an unknown field is ignored, so a newer file imports best-effort.
pub(crate) const VERSION: u32 = 1;
/// The largest file Import reads: a library of thousands of formulas is a few hundred KiB.
pub(crate) const FILE_MAX: u64 = 4 * 1024 * 1024;
/// A longer name is cut; a longer source is not a formula and is skipped.
const NAME_MAX: usize = 120;
const SOURCE_MAX: usize = 16 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct SavedFormula {
    pub(crate) name: String,
    /// The step as written; statements on separate lines.
    pub(crate) source: String,
    /// `p1`… as typed, `[re, im]` — only the ones the formula reads.
    #[serde(default)]
    pub(crate) params: Vec<[String; 2]>,
    /// Its slice, as one line (`formula_slice::Slice::line`); empty without one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) slice: String,
    /// Where Apply shows it: without one, a formula opens on the home view, which for many is not
    /// where the picture is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) view: Option<StartView>,
    /// A line on what it is (the collection's entries have one).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) about: String,
    /// The collection's grouping ("Powers and folds", "Julia sets", …).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) category: String,
}

/// A formula's starting view, as TEXT so a deep one keeps every digit: the center, the
/// magnification (1 = the home view; height-anchored, so the same at any window size), the
/// iteration count, and — for a Julia set — Julia mode with its constant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct StartView {
    /// `[re, im]` as decimals.
    pub(crate) center: [String; 2],
    /// As the go-to field reads it: "4", "2.5e12", "1e500".
    pub(crate) zoom: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) iterations: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) julia: Option<[String; 2]>,
    /// The inside it opens with, by key (`InteriorMode::key`): a formula whose orbits settle opens
    /// with its basins ("basin", design/custom-formulas.md §12). None: the inside as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) inside: Option<String>,
}

/// The most iterations a starting view may ask for (a view file's limit).
const VIEW_ITER_MAX: u32 = 10_000_000;
/// The deepest starting view, in octaves (a view file's limit).
const VIEW_OCTAVES_MAX: f64 = 3.4e7;
/// The longest center coordinate a starting view keeps, in characters (~1e1,000,000×).
const CENTER_TEXT_MAX: usize = 1_000_000;

impl StartView {
    /// `log2` of the magnification, if the zoom reads and is within the limit.
    pub(crate) fn log2_zoom(&self) -> Option<f64> {
        crate::parse_zoom_to_log2(&self.zoom).filter(|l| l.abs() <= VIEW_OCTAVES_MAX)
    }

    /// The Julia constant, if this is a Julia set and it reads.
    pub(crate) fn julia_c(&self) -> Option<(f64, f64)> {
        let [re, im] = self.julia.as_ref()?;
        let (re, im) = (re.trim().parse::<f64>().ok()?, im.trim().parse::<f64>().ok()?);
        (re.is_finite() && im.is_finite()).then_some((re, im))
    }

    /// The view as it may be used: untrusted (an imported file), so a center that does not read as
    /// a finite number, a zoom that does not read or is out of range, or a Julia constant that does
    /// not read makes no view at all; the iteration count is clamped.
    fn tidy(self) -> Option<StartView> {
        let finite = |s: &str| fractadyne_core::parse_bf(s.trim()).is_some();
        // ⛔Never CUT a coordinate (review 2026-11-16, finding 15): the center is written mantissa
        // first and exponent last (`4.2241…e-1`), so cutting it at 20,000 characters dropped the
        // exponent of any view deeper than ~1e20000 and moved it off the set. A center longer than
        // this (a view deeper than ~1e1,000,000) makes no view; the formula opens at home.
        if self.center.iter().any(|c| c.trim().len() > CENTER_TEXT_MAX) {
            return None;
        }
        let v = StartView {
            center: [self.center[0].trim().to_string(), self.center[1].trim().to_string()],
            zoom: self.zoom.trim().chars().take(64).collect(),
            iterations: self.iterations.map(|n| n.clamp(16, VIEW_ITER_MAX)),
            julia: self.julia.map(|[re, im]| [re.trim().to_string(), im.trim().to_string()]),
            // An inside this build does not know is dropped, not a reason to refuse the view.
            inside: self
                .inside
                .map(|k| k.trim().to_string())
                .filter(|k| crate::InteriorMode::parse_key(k).is_some()),
        };
        let ok = finite(&v.center[0]) && finite(&v.center[1]) && v.log2_zoom().is_some();
        (ok && (v.julia.is_none() || v.julia_c().is_some())).then_some(v)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct FormulaFile {
    #[serde(default)]
    format: String,
    #[serde(default)]
    version: u32,
    #[serde(default)]
    formula: Vec<SavedFormula>,
}

impl SavedFormula {
    /// The entry as stored: line breaks as `\n` (a CR LF or lone CR from another editor becomes one
    /// — `str::lines` would miss the lone CR), other control characters dropped, the name trimmed
    /// and cut to [`NAME_MAX`] (a blank one named after the source), at most [`MAX_PARAMS`]
    /// parameters. `None` for an empty source or one past [`SOURCE_MAX`]. Repair, don't reject:
    /// everything else stays as written, including a source that no longer parses (the list says
    /// why; it may be a newer build's formula, and it can still be edited).
    pub(crate) fn tidy(self) -> Option<SavedFormula> {
        let mut source = String::with_capacity(self.source.len());
        let mut chars = self.source.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    source.push('\n');
                }
                '\n' | '\t' => source.push(ch),
                c if c.is_control() => {}
                c => source.push(c),
            }
        }
        let source = source.trim().to_string();
        if source.is_empty() || source.len() > SOURCE_MAX {
            return None;
        }
        let one_line = |s: &str| -> String { s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect() };
        let mut name: String = one_line(&self.name).trim().chars().take(NAME_MAX).collect();
        if name.is_empty() {
            name = first_statement(&source).chars().take(40).collect();
        }
        let params = self
            .params
            .into_iter()
            .take(MAX_PARAMS)
            .map(|[re, im]| [one_line(&re).trim().to_string(), one_line(&im).trim().to_string()])
            .collect();
        let line = |s: &str, max: usize| one_line(s).trim().chars().take(max).collect::<String>();
        Some(SavedFormula {
            name,
            source,
            params,
            // ⛔Never cut to a length: half an anchor's digits are another plane.
            slice: one_line(&self.slice).trim().to_string(),
            view: self.view.and_then(StartView::tidy),
            about: line(&self.about, 400),
            category: line(&self.category, 60),
        })
    }

    /// The same formula, whatever the names: the same source, slice and parameter values (a
    /// parameter missing on one side is 0, as the formula reads it; "0.50" is "0.5").
    pub(crate) fn same_formula(&self, other: &SavedFormula) -> bool {
        let same_number = |a: &str, b: &str| match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
            (Ok(x), Ok(y)) => x == y,
            _ => a.trim() == b.trim(),
        };
        let zero = ["0".to_string(), "0".to_string()];
        let n = self.params.len().max(other.params.len());
        self.source.trim() == other.source.trim()
            && self.slice.trim() == other.slice.trim()
            && (0..n).all(|i| {
                let (a, b) = (self.params.get(i).unwrap_or(&zero), other.params.get(i).unwrap_or(&zero));
                same_number(&a[0], &b[0]) && same_number(&a[1], &b[1])
            })
    }

    /// The source on one line for a list row: statements joined by the language's own `, `.
    pub(crate) fn one_line(&self) -> String {
        self.source.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", ")
    }
}

/// The collection that comes with the app, a formula file of our own (written from the
/// mathematics: no formula corpus is bundled, design/custom-formulas.md §10).
const COLLECTION: &str = include_str!("../assets/formulas/collection.toml");

/// The collection, in the file's order (grouped by category), each entry with its starting view.
/// Read once. An entry `tidy` would drop, or a view it would refuse, is a test failure.
pub(crate) fn collection() -> &'static [SavedFormula] {
    static ALL: std::sync::OnceLock<Vec<SavedFormula>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        parse_file(COLLECTION).map(|list| list.into_iter().filter_map(SavedFormula::tidy).collect()).unwrap_or_default()
    })
}

/// A magnification as text, from its `log2`: plainly while it is a modest number ("2.5", "4096"),
/// in scientific form past that ("1.2346e500") — `parse_zoom_to_log2` reads both, at any depth.
pub(crate) fn zoom_text(log2: f64) -> String {
    if log2.abs() < 40.0 {
        let s = format!("{:.6}", log2.exp2());
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        let l10 = log2 * std::f64::consts::LOG10_2;
        let e = l10.floor();
        format!("{:.4}e{}", 10f64.powf(l10 - e), e as i64)
    }
}

/// The first statement that is not a comment, for naming an unnamed entry.
fn first_statement(source: &str) -> &str {
    source
        .lines()
        .map(|l| l.split(';').next().unwrap_or("").trim())
        .find(|l| !l.is_empty())
        .unwrap_or("formula")
}

/// Alphabetical, ignoring case — the order the gradient library keeps.
pub(crate) fn sort(list: &mut [SavedFormula]) {
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name)));
}

/// Save `entry` under its name, REPLACING an entry of that name: saving twice under one name means
/// "update it" (as in the gradient library). Returns whether an entry was replaced, or `None` if
/// the entry is empty (see [`SavedFormula::tidy`]).
pub(crate) fn upsert(list: &mut Vec<SavedFormula>, entry: SavedFormula) -> Option<bool> {
    let entry = entry.tidy()?;
    let replaced = match list.iter().position(|f| f.name == entry.name) {
        Some(i) => {
            list[i] = entry;
            true
        }
        None => {
            list.push(entry);
            false
        }
    };
    sort(list);
    Some(replaced)
}

/// What an import did, for the sentence that reports it.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct MergeReport {
    pub(crate) added: usize,
    /// Formulas the library already holds (under any name): skipped.
    pub(crate) duplicates: usize,
    /// `(name in the file, name given)`: a DIFFERENT formula whose name was taken.
    pub(crate) renamed: Vec<(String, String)>,
    /// Empty or oversized sources: skipped.
    pub(crate) skipped: usize,
}

/// Add `incoming` to `list` without losing anything already there: a formula the library already
/// holds is skipped, and a new formula whose name is taken is added as "name (2)" rather than
/// replacing the entry of that name — an import must never overwrite the user's own work.
pub(crate) fn merge(list: &mut Vec<SavedFormula>, incoming: Vec<SavedFormula>) -> MergeReport {
    use std::collections::HashSet;
    let mut report = MergeReport::default();
    // Indexed, as a `.frm` file brings thousands: a source not among these is no duplicate, and a
    // name not among these is free.
    let mut sources: HashSet<String> = list.iter().map(|f| f.source.trim().to_string()).collect();
    let mut names: HashSet<String> = list.iter().map(|f| f.name.clone()).collect();
    for entry in incoming {
        let Some(entry) = entry.tidy() else {
            report.skipped += 1;
            continue;
        };
        if sources.contains(entry.source.trim()) && list.iter().any(|f| f.same_formula(&entry)) {
            report.duplicates += 1;
            continue;
        }
        let mut name = entry.name.clone();
        if names.contains(&name) {
            name = (2..).map(|k| format!("{} ({k})", entry.name)).find(|n| !names.contains(n)).expect("unbounded");
            report.renamed.push((entry.name.clone(), name.clone()));
        }
        sources.insert(entry.source.trim().to_string());
        names.insert(name.clone());
        list.push(SavedFormula { name, ..entry });
        report.added += 1;
    }
    sort(list);
    report
}

/// What a Fractint `.frm` file holds for the library: its entries that read, as library entries
/// (each parameter it reads at 0, as Fractint's are without a `.par`; what the translation changed
/// in `about`), and those that do not, counted by why.
#[derive(Debug, Default)]
pub(crate) struct FrmImport {
    pub(crate) formulas: Vec<SavedFormula>,
    /// `(why, how many)`, the commonest first.
    pub(crate) unread: Vec<(String, usize)>,
}

impl FrmImport {
    pub(crate) fn unread_total(&self) -> usize {
        self.unread.iter().map(|(_, n)| n).sum()
    }

    /// The sentence the import's toast adds: how many did not read, and the commonest reason.
    pub(crate) fn sentence(&self) -> Option<String> {
        let n = self.unread_total();
        let (why, _) = self.unread.first()?;
        Some(tr!(formula_import_frm_unread, count = n, why = why))
    }
}

/// Read a `.frm` file (bytes: the DOS-era ones are Latin-1) named `file`.
pub(crate) fn from_frm(bytes: &[u8], file: &str) -> FrmImport {
    let mut out = FrmImport::default();
    let mut why: Vec<(String, usize)> = Vec::new();
    for e in fractadyne_core::ir::frm::read_frm_bytes(bytes) {
        match (e.reads, fractadyne_core::ir::parse::parse(&e.source)) {
            (Ok(()), Ok(f)) => {
                // The notes start with a name (`fn1`, `f3`) as often as not: joined, not capitalized.
                let about = if e.notes.is_empty() {
                    format!("From {file}.")
                } else {
                    format!("From {file}: {}.", e.notes.join("; "))
                };
                out.formulas.push(SavedFormula {
                    name: e.name,
                    source: e.source,
                    params: vec![["0".to_string(), "0".to_string()]; f.param_count()],
                    about,
                    ..Default::default()
                });
            }
            (Err(m), _) | (_, Err(fractadyne_core::ir::parse::ParseError { message: m, .. })) => {
                // "`whitesq`: screen and view variables…" and "`scrnpix`: …" are one reason.
                let m = match m.strip_prefix('`').and_then(|r| r.split_once("`: ")) {
                    Some((_, reason)) => reason.to_string(),
                    None => m,
                };
                match why.iter_mut().find(|(w, _)| *w == m) {
                    Some(slot) => slot.1 += 1,
                    None => why.push((m, 1)),
                }
            }
        }
    }
    why.sort_by_key(|a| std::cmp::Reverse(a.1));
    out.unread = why;
    out
}

impl MergeReport {
    /// One sentence for the toast: what was added, then what else happened (each a clause of its
    /// own, joined with "; "). `file` is the file's name.
    pub(crate) fn sentence(&self, file: &str) -> String {
        let mut notes = Vec::new();
        if self.duplicates > 0 {
            notes.push(tr!(formula_import_note_duplicates, count = self.duplicates));
        }
        match self.renamed.as_slice() {
            [] => {}
            [(from, to)] => notes.push(tr!(formula_import_note_renamed_one, from = from, to = to)),
            many => notes.push(tr!(formula_import_note_renamed, count = many.len())),
        }
        if self.skipped > 0 {
            notes.push(tr!(formula_import_note_skipped, count = self.skipped));
        }
        let notes = notes.join("; ");
        match (self.added, notes.is_empty()) {
            (0, true) => tr!(formula_import_nothing_new, file = file),
            (0, false) => tr!(formula_import_nothing_new_notes, file = file, notes = notes),
            (n, true) => tr!(formula_import_added, count = n, file = file),
            (n, false) => tr!(formula_import_added_notes, count = n, file = file, notes = notes),
        }
    }
}

/// The formulas in a formula file, or why it is not one.
pub(crate) fn parse_file(text: &str) -> Result<Vec<SavedFormula>, String> {
    let file: FormulaFile = match toml::from_str(text) {
        Ok(f) => f,
        Err(e) => {
            // ⭐A file with an entry that does not read still gives the entries that do (review
            // 2026-11-16): a library set aside for one bad entry could not be imported back at all.
            if let Some((formula, _)) = fractadyne_state::durable::salvage_entries::<SavedFormula>(text, "formula") {
                if !formula.is_empty() {
                    return Ok(formula);
                }
            }
            // The toml crate's message carries a source snippet over several lines; the first says it.
            let e = e.to_string();
            return Err(tr!(formula_file_not_formulas, why = e.lines().next().unwrap_or("unreadable").trim()));
        }
    };
    if !file.format.is_empty() && file.format != FORMAT {
        return Err(tr!(formula_file_other_format, format = &file.format));
    }
    if file.formula.is_empty() {
        return Err(tr!(formula_file_no_formulas));
    }
    Ok(file.formula)
}

/// A formula file holding `list`.
pub(crate) fn file_text(list: &[SavedFormula]) -> String {
    let file = FormulaFile { format: FORMAT.to_string(), version: VERSION, formula: list.to_vec() };
    let body = toml::to_string_pretty(&file).expect("strings and arrays of strings always serialize");
    format!(
        "# Fractadyne custom formulas. Import them with Fractal > Formula library > Import.\n\
         # Each [[formula]] has a name, the step's source and p1, p2, ... as [re, im] text.\n\n{body}"
    )
}

/// `formulas.toml` in the config dir (which honors `FRACTADYNE_CONFIG_DIR`).
pub(crate) fn library_path() -> Option<PathBuf> {
    fractadyne_state::config_dir().map(|d| d.join("formulas.toml"))
}

/// The saved library, and a sentence for the user if the file exists but could not be used.
pub(crate) fn load() -> (Vec<SavedFormula>, Option<String>) {
    match library_path() {
        Some(p) => load_from(&p),
        None => (Vec::new(), None),
    }
}

/// [`load`] from `path`. A missing file is an empty library. A file that does not parse is MOVED
/// ASIDE (`formulas.unreadable.toml`, or `…-2`…) so the next save cannot destroy it; Import reads
/// the entries of it that still read back ([`parse_file`]).
pub(crate) fn load_from(path: &Path) -> (Vec<SavedFormula>, Option<String>) {
    let problem = match std::fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Vec::new(), None),
        // ⚠A file that cannot be READ right now (locked by a scanner, say) is not a damaged one:
        // it was moved aside like one, and its good content left the library (review 2026-11-16).
        // It is left where it is; a save merges with it then, and refuses while it stays unreadable.
        Err(e) => {
            crate::diag::log_line("formula", &format!("The formula library could not be read now ({e}); left as it is."));
            return (Vec::new(), None);
        }
        Ok(bytes) => match std::str::from_utf8(&bytes).map_err(|e| e.to_string()).and_then(|text| {
            toml::from_str::<FormulaFile>(text).map_err(|e| e.to_string().lines().next().unwrap_or("unreadable").trim().to_string())
        }) {
            Ok(file) => {
                let mut list: Vec<SavedFormula> = file.formula.into_iter().filter_map(SavedFormula::tidy).collect();
                sort(&mut list);
                return (list, None);
            }
            Err(e) => e,
        },
    };
    let aside = (1..100)
        .map(|k| {
            let name = if k == 1 { "formulas.unreadable.toml".to_string() } else { format!("formulas.unreadable-{k}.toml") };
            path.with_file_name(name)
        })
        .find(|p| !p.exists());
    let moved = aside.as_ref().filter(|a| std::fs::rename(path, a).is_ok());
    // The log says it in English; the user is told in the language in use.
    let (log, note) = match moved {
        Some(a) => (
            format!(
                "The formula library could not be read ({problem}). It was kept as {} and a new, empty library started.",
                a.display()
            ),
            tr!(formula_library_unreadable_kept, why = &problem, path = a.display().to_string()),
        ),
        None => (
            format!(
                "The formula library could not be read ({problem}), nor moved aside: copy {} somewhere safe \
                 before saving a formula, which replaces it.",
                path.display()
            ),
            tr!(formula_library_unreadable_stuck, why = &problem, path = path.display().to_string()),
        ),
    };
    crate::diag::log_line("formula", &log);
    (Vec::new(), Some(note))
}

/// Write the library to [`library_path`], merged with the file as it is on disk: `base` is what
/// this copy of the app last read or wrote, `ours` what it holds now. Returns the library written,
/// which the caller keeps as both its list and its next base.
///
/// ⭐Review 2026-11-16 (finding 16): a save wrote this copy's list whole, so a second running copy's
/// formulas, saved meanwhile, were erased by the first copy's next save.
pub(crate) fn save_merged(base: &[SavedFormula], ours: &[SavedFormula]) -> Result<Vec<SavedFormula>, String> {
    let path = library_path().ok_or_else(|| tr!(formula_library_no_config_dir))?;
    save_merged_to(&path, base, ours)
}

/// [`save_merged`] to `path`.
pub(crate) fn save_merged_to(path: &Path, base: &[SavedFormula], ours: &[SavedFormula]) -> Result<Vec<SavedFormula>, String> {
    use fractadyne_state::durable::{merge3, read_entries_on_disk, OnDisk};
    let theirs: Vec<SavedFormula> = match read_entries_on_disk::<SavedFormula>(path, "formula").map_err(|e| e.to_string())? {
        OnDisk::Missing => Vec::new(),
        // Tidied as a load tidies, so an entry this copy holds compares equal to itself on disk.
        OnDisk::Entries(v) => v.into_iter().filter_map(SavedFormula::tidy).collect(),
        OnDisk::NotReadable => base.to_vec(),
    };
    let mut merged = merge3(base, ours, &theirs);
    sort(&mut merged);
    save_to(path, &merged)?;
    Ok(merged)
}

/// Write the library to `path`, atomically ([`fractadyne_state::durable::write_atomic`]): a temp
/// file beside it, flushed, then renamed over it, so a crash mid-write leaves the old library.
pub(crate) fn save_to(path: &Path, list: &[SavedFormula]) -> Result<(), String> {
    fractadyne_state::durable::write_atomic(path, file_text(list).as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../tests/unit/formula_library/tests.rs"]
mod tests;
