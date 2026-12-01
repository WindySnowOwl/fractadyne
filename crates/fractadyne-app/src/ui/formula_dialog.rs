//! The "Custom formula" dialog (design/custom-formulas.md §4.8, first cut): a text field for the
//! step in Fractint-style expressions, the parameters it reads, a syntax check as you type, and
//! Apply. Apply generates the formula's shader, compiles its pipelines off the render thread
//! (~1.4 s on the RTX 3080) while the view keeps rendering, and then shows it; the view is kept when a custom
//! formula is already showing, so a formula can be refined in place.

use crate::custom_formula::CustomFormula;
use crate::formula_library::StartView;
use crate::FractadyneApp;
use fractadyne_core::ir::parse::{parse, MAX_PARAMS};

pub(crate) struct FormulaDialog {
    pub(crate) open: bool,
    pub(crate) source: String,
    /// `p1`…`p5` as typed, (re, im).
    pub(crate) params: [(String, String); MAX_PARAMS],
    /// Why the last Apply did not take (a parse error names its line and column).
    pub(crate) error: Option<String>,
    /// The keypad's open tab.
    pub(crate) tab: crate::ui::formula_keypad::Tab,
    /// The text field's completion list.
    pub(crate) completion: crate::ui::formula_editor::Completion,
    /// The textbook layout's type specimen window (opened by the uitest only).
    pub(crate) specimen: bool,
    /// Show the formula typeset (Textbook) instead of as text; persisted with the session.
    pub(crate) textbook: bool,
    /// The Textbook editor's document, caret and history (it follows `source`).
    pub(crate) editor: crate::ui::textbook::edit::Editor,
    /// An applied formula whose pipelines are compiling off the render thread. The view keeps
    /// showing what it shows until they are ready, then switches (`poll_formula_compile`).
    pub(crate) pending: Option<PendingFormula>,
    /// The name the text is saved under in the formula library; follows the entry last loaded or
    /// saved, so saving again updates it.
    pub(crate) save_name: String,
    /// The starting view of the entry last loaded (from the collection or the library), and the
    /// text it came with: Apply goes there while the text is still that entry's.
    pub(crate) loaded_view: Option<(String, StartView)>,
    /// The slice ("" = none) of the entry last loaded, by its text, as `loaded_view` is. Until that
    /// entry is shown ([`FormulaDialog::now_showing`]) or the panel changes the slice on screen
    /// ([`FormulaDialog::slice_changed`]), it goes before the one on screen: two entries can differ
    /// in their slice alone.
    pub(crate) loaded_slice: Option<(String, String)>,
    /// The Controls panel's "Through two points" boxes.
    pub(crate) slice_points: crate::ui::formula_slice::SlicePoints,
    /// Which formula's sliders the Controls panel last scrolled to (a hash of its text; 0, none):
    /// it scrolls to them once, when a formula that has any appears, wherever it was loaded from.
    pub(crate) sliders_seen: u64,
    /// The text Copy last put on the clipboard: "Copied" shows while the formula is still that.
    pub(crate) copied: Option<String>,
}

/// A formula waiting for its pipelines (`fractadyne_gpu::compile_custom_async`).
pub(crate) struct PendingFormula {
    pub(super) formula: CustomFormula,
    /// Where to show it once it is ready.
    view: Option<StartView>,
    rx: std::sync::mpsc::Receiver<fractadyne_gpu::PreparedCustom>,
    started: std::time::Instant,
}

impl Default for FormulaDialog {
    fn default() -> Self {
        FormulaDialog {
            open: false,
            source: "z = z^2 + c".into(),
            params: std::array::from_fn(|_| ("0".to_string(), "0".to_string())),
            error: None,
            tab: Default::default(),
            completion: Default::default(),
            specimen: false,
            textbook: false,
            editor: Default::default(),
            pending: None,
            save_name: String::new(),
            loaded_view: None,
            loaded_slice: None,
            slice_points: Default::default(),
            sliders_seen: 0,
            copied: None,
        }
    }
}

/// The formula as text for the clipboard: the source as written, then each parameter it reads as a
/// comment (`; p1 = 0.5, -0.25`). The parser skips comments, so the text pastes back into the
/// editor as the same formula, and whoever reads it, in a post or a message, has the values it was
/// drawn with. An empty part of a parameter reads 0, as Apply reads it.
pub(crate) fn clipboard_text(source: &str, params: &[(String, String)]) -> String {
    let mut s = source.trim_end().to_string();
    let part = |v: &str| if v.trim().is_empty() { "0".to_string() } else { v.trim().to_string() };
    for (i, (re, im)) in params.iter().enumerate() {
        s.push_str(&format!("\n; p{} = {}, {}", i + 1, part(re), part(im)));
    }
    s
}

/// Whether two texts are the same formula: compared parsed, so a comment or a slider line changes
/// nothing.
fn same_formula(a: &str, b: &str) -> bool {
    a.trim() == b.trim() || matches!((parse(a.trim()), parse(b.trim())), (Ok(a), Ok(b)) if a == b)
}

#[cfg(test)]
#[path = "../../tests/unit/ui/formula_dialog/tests.rs"]
mod tests;

impl FormulaDialog {
    fn set_params(&mut self, params: &[(f64, f64)]) {
        for (i, slot) in self.params.iter_mut().enumerate() {
            let (re, im) = params.get(i).copied().unwrap_or((0.0, 0.0));
            *slot = (re.to_string(), im.to_string());
        }
    }

    /// One number's field, as a slider in the Controls panel moves it.
    pub(crate) fn set_value(&mut self, param: usize, part: crate::formula_sliders::Part, value: f64) {
        if let Some((re, im)) = self.params.get_mut(param) {
            *(if part == crate::formula_sliders::Part::Re { re } else { im }) = value.to_string();
        }
    }

    /// Put a library entry in the dialog: its text, its parameters as typed (the rest 0), its name.
    pub(crate) fn load_entry(&mut self, e: &crate::formula_library::SavedFormula) {
        self.source = e.source.clone();
        for (i, slot) in self.params.iter_mut().enumerate() {
            *slot = match e.params.get(i) {
                Some([re, im]) => (re.clone(), im.clone()),
                None => ("0".to_string(), "0".to_string()),
            };
        }
        self.save_name = e.name.clone();
        self.error = None;
        self.loaded_view = e.view.clone().map(|v| (e.source.clone(), v));
        self.loaded_slice = Some((e.source.clone(), e.slice.clone()));
    }

    /// Put a formula that was applied in the dialog. While it is on screen the dialog follows its
    /// slice there; otherwise it holds the slice itself, or Apply would show it without one.
    fn load_applied(&mut self, c: &CustomFormula, on_screen: bool) {
        self.source = c.source.clone();
        self.set_params(&c.params);
        self.loaded_slice = (!on_screen).then(|| (c.source.clone(), c.slice_line()));
    }

    /// `c` is on screen now. If it is the loaded entry, slice and all, the dialog follows the slice
    /// on screen from here. Another (an older Apply, only now compiled) leaves the entry's alone.
    fn now_showing(&mut self, c: &CustomFormula) {
        let is_it = |(src, line): &(String, String)| {
            same_formula(src, &c.source) && crate::formula_slice::Slice::from_text(line).is_ok_and(|s| s == c.slice)
        };
        if self.loaded_slice.as_ref().is_some_and(is_it) {
            self.loaded_slice = None;
        }
    }

    /// The panel changed the slice of `source`: the dialog follows it, as its fields follow the
    /// panel's sliders.
    pub(crate) fn slice_changed(&mut self, source: &str) {
        if self.loaded_slice.as_ref().is_some_and(|(src, _)| same_formula(src, source)) {
            self.loaded_slice = None;
        }
    }

    /// The loaded entry's starting view, if the text is still that entry's.
    fn view_for_apply(&self) -> Option<StartView> {
        let (src, v) = self.loaded_view.as_ref()?;
        (src.trim() == self.source.trim()).then(|| v.clone())
    }

    /// The slice the dialog's formula is applied and saved with: the loaded entry's while this is still
    /// its formula (until `loaded_slice` is let go), else the one `shown` has while that is this
    /// formula. Another starts without one. "" = none.
    fn slice_line(&self, shown: Option<&CustomFormula>) -> String {
        match &self.loaded_slice {
            Some((src, line)) if same_formula(src, &self.source) => line.clone(),
            _ => shown.filter(|c| same_formula(&c.source, &self.source)).map(CustomFormula::slice_line).unwrap_or_default(),
        }
    }

    /// The typed parameters, or which one is not a number.
    pub(crate) fn parsed_params(&self, used: usize) -> Result<Vec<(f64, f64)>, String> {
        self.params[..used]
            .iter()
            .enumerate()
            .map(|(i, (re, im))| {
                let num = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite());
                match (num(re), num(im)) {
                    (Some(re), Some(im)) => Ok((re, im)),
                    _ => Err(tr!(formula_param_not_numbers, name = format!("p{}", i + 1))),
                }
            })
            .collect()
    }
}

impl FractadyneApp {
    /// Open the dialog on the current custom formula (or the default one).
    pub(crate) fn open_formula_dialog(&mut self) {
        if let Some(c) = self.custom.clone() {
            self.formula_dialog.load_applied(&c, self.fractal == crate::FractalKind::Custom);
            // Named as its library entry, if it is one, so Save updates that entry.
            if let Some(i) = self.live_library_formula() {
                self.formula_dialog.save_name = self.saved_formulas[i].name.clone();
            }
        }
        self.formula_dialog.error = None;
        self.formula_dialog.open = true;
    }

    /// Make `c` the custom formula and show it. Switching INTO Custom resets to its home view like
    /// any family switch; re-applying while it shows keeps the view.
    pub(crate) fn apply_custom_formula(&mut self, c: CustomFormula) {
        crate::calibration::set_custom_factor(c.shader.cost_factor);
        crate::diag::log_line(
            "formula",
            &format!(
                "custom formula applied: {:?} (params {:?}, {:?} precision, cost factor {:.2})",
                c.source,
                &c.params[..c.params_used()],
                c.shader.precision,
                c.shader.cost_factor
            ),
        );
        self.formula_dialog.now_showing(&c);
        self.custom = Some(std::sync::Arc::new(c));
        if self.fractal == crate::FractalKind::Custom {
            // `set_fractal` is a no-op for the family already shown, but the step changed: a
            // reference orbit (or one in flight) is the OLD formula's and must not be reused.
            self.invalidate_refs();
        }
        self.set_fractal(crate::FractalKind::Custom);
    }

    /// The slice the dialog's formula is applied and saved with ([`FormulaDialog::slice_line`]). A
    /// formula still compiling counts as the one on screen: it is about to be.
    pub(crate) fn formula_dialog_slice_line(&self) -> String {
        let pending = self.formula_dialog.pending.as_ref().map(|p| &p.formula);
        let shown = || self.custom.as_deref().filter(|_| self.fractal == crate::FractalKind::Custom);
        self.formula_dialog.slice_line(pending.or_else(shown))
    }

    /// The dialog's Apply.
    pub(crate) fn apply_dialog_formula(&mut self) {
        let used = parse(&self.formula_dialog.source).map(|f| f.param_count()).unwrap_or(0);
        let result = self.formula_dialog.parsed_params(used).and_then(|p| {
            let slice = crate::formula_slice::Slice::from_text(&self.formula_dialog_slice_line())?;
            CustomFormula::compile_sliced(&self.formula_dialog.source, &p, slice)
        });
        match result {
            Ok(c) => {
                self.formula_dialog.error = None;
                let view = self.formula_dialog.view_for_apply();
                self.apply_custom_formula_async(c, view);
            }
            Err(e) => self.formula_dialog.error = Some(e),
        }
    }

    /// Apply `c` once its pipelines are compiled OFF the render thread, which otherwise builds them
    /// on the first frame that draws it (`prepare_custom_now`): ~1.4 s of frozen window. Until
    /// then the view keeps rendering what it shows. With pipelines that are ready, as when only a
    /// parameter's value changed, or with no renderer to compile against (the render thread compiles),
    /// it applies at once. `view`: where
    /// to show it — a collection or library entry's starting view — once it is shown.
    pub(crate) fn apply_custom_formula_async(&mut self, c: CustomFormula, view: Option<StartView>) {
        let rx = self
            .render_state
            .as_ref()
            .filter(|rs| !fractadyne_gpu::custom_ready(rs, &c.shader))
            .and_then(|rs| fractadyne_gpu::compile_custom_async(rs, c.shader.clone()));
        // Applied at once, it replaces an older Apply still compiling too.
        self.formula_dialog.pending = None;
        match rx {
            // A newer Apply replaces an older one still compiling; that worker's result is dropped.
            Some(rx) => {
                self.formula_dialog.pending =
                    Some(PendingFormula { formula: c, view, rx, started: std::time::Instant::now() })
            }
            None => self.apply_custom_formula_at(c, view),
        }
    }

    /// [`Self::apply_custom_formula`], then the starting view if there is one: AFTER, as switching
    /// into Custom goes to its home view.
    fn apply_custom_formula_at(&mut self, c: CustomFormula, view: Option<StartView>) {
        self.apply_custom_formula(c);
        if let Some(v) = view {
            self.apply_start_view(&v);
        }
    }

    /// Switch to a pending formula whose pipelines have arrived: install them, then apply, in the
    /// same update — so the frame that first draws the formula finds them ready.
    pub(crate) fn poll_formula_compile(&mut self, ctx: &egui::Context) {
        let Some(p) = self.formula_dialog.pending.as_ref() else { return };
        match p.rx.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                crate::diag::repaint_after(ctx, std::time::Duration::from_millis(30));
            }
            got => {
                let p = self.formula_dialog.pending.take().expect("checked above");
                match (got, self.render_state.as_ref()) {
                    (Ok(prepared), Some(rs)) => {
                        crate::diag::log_line(
                            "formula",
                            &format!(
                                "custom formula pipelines compiled off the render thread in {:.0} ms",
                                p.started.elapsed().as_secs_f64() * 1000.0
                            ),
                        );
                        fractadyne_gpu::install_custom(rs, prepared);
                    }
                    // The worker died (or the renderer went away): the render thread compiles.
                    _ => crate::diag::log_line("formula", "off-thread compile failed; the render thread compiles"),
                }
                self.apply_custom_formula_at(p.formula, p.view);
            }
        }
    }

    pub(crate) fn draw_formula_dialog(&mut self, ctx: &egui::Context) {
        if self.formula_dialog.specimen {
            crate::ui::textbook::specimen_window(ctx, &mut self.formula_dialog.specimen);
        }
        if !self.formula_dialog.open {
            return;
        }
        let mut open = true;
        let mut apply = false;
        let (mut save, mut library, mut copy) = (false, false, false);
        let mut example: Option<usize> = None;
        // The syntax check runs on every frame the dialog is open: parsing is microseconds, and a
        // message that describes the text on screen can never be stale.
        let check = parse(&self.formula_dialog.source);
        let used = check.as_ref().map(|f| f.param_count()).unwrap_or(0);
        let reads = check.as_ref().ok().and_then(|f| fractadyne_gpu::custom::params_read(f).ok()).unwrap_or_default();
        egui::Window::new(tr!(formula_dialog_title))
            .id(egui::Id::new("fractadyne.formula-dialog"))
            .open(&mut open)
            .resizable(true)
            .default_width(460.0)
            .show(ctx, |ui| {
                let was_textbook = self.formula_dialog.textbook;
                ui.horizontal(|ui| {
                    // The controls first, from the right; the intro then takes the room left and
                    // wraps in it. Laid out before them, a longer translation ran under them.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Laid out right to left: Textbook | Text appear as Text | Textbook.
                        ui.selectable_value(&mut self.formula_dialog.textbook, true, tr!(formula_dialog_textbook))
                            .on_hover_text(tr!(formula_dialog_textbook_hover));
                        ui.selectable_value(&mut self.formula_dialog.textbook, false, tr!(formula_dialog_text))
                            .on_hover_text(tr!(formula_dialog_text_hover));
                        ui.separator();
                        if self.formula_dialog.textbook
                            && ui
                                .small_button("LaTeX")
                                .on_hover_text(tr!(formula_dialog_latex_hover))
                                .clicked()
                        {
                            ui.ctx().copy_text(crate::ui::textbook::latex::latex(&self.formula_dialog.source));
                        }
                        // The formula as text, in either mode: to paste into a post, or back here.
                        copy = ui
                            .small_button(format!("{} {}", crate::icons::COPY, tr!(formula_dialog_copy)))
                            .on_hover_text(tr!(formula_dialog_copy_hover))
                            .clicked();
                        // The collection, by category: picking one loads it (and its view, which
                        // Apply goes to while the text is unchanged).
                        egui::ComboBox::from_id_salt("formula_examples")
                            .selected_text(tr!(formula_dialog_examples))
                            .height(420.0)
                            .show_ui(ui, |ui| {
                                let mut heading = "";
                                for (i, e) in crate::formula_library::collection().iter().enumerate() {
                                    if e.category != heading {
                                        heading = &e.category;
                                        ui.label(egui::RichText::new(heading).small().strong());
                                    }
                                    let tip = format!("{}\n\n{}", e.about, e.source);
                                    if ui.selectable_label(false, &e.name).on_hover_text(tip).clicked() {
                                        example = Some(i);
                                    }
                                }
                            });
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(tr!(formula_dialog_intro)).weak().small()).wrap());
                        });
                    });
                });
                let text_id = egui::Id::new("formula_source");
                let book_id = egui::Id::new("formula_textbook");
                // Text mode at source byte `at`, its field focused.
                let to_text = |ui: &egui::Ui, src: &str, at: usize| {
                    let ch = src[..at.min(src.len())].chars().count();
                    crate::ui::formula_editor::store_cursor(ui.ctx(), text_id, ch);
                    ui.ctx().memory_mut(|m| m.request_focus(text_id));
                };
                // The toggle moves the caret across: to the line the other mode's caret was on.
                if self.formula_dialog.textbook != was_textbook {
                    let src = &self.formula_dialog.source;
                    if self.formula_dialog.textbook {
                        let ch = crate::ui::formula_editor::stored_cursor(ui.ctx(), text_id).unwrap_or(0);
                        let byte = src.char_indices().nth(ch).map_or(src.len(), |(b, _)| b);
                        self.formula_dialog.editor.sync(src);
                        self.formula_dialog.editor.place_at(byte);
                        ui.ctx().memory_mut(|m| m.request_focus(book_id));
                    } else {
                        to_text(ui, src, self.formula_dialog.editor.caret_offset());
                    }
                }
                if self.formula_dialog.textbook {
                    let out = crate::ui::textbook::editor::show(
                        ui,
                        book_id,
                        &mut self.formula_dialog.editor,
                        &mut self.formula_dialog.source,
                        96.0,
                        check.as_ref().err().map(|e| e.line),
                    );
                    if out.changed {
                        self.formula_dialog.error = None;
                    }
                    // A line that does not read is edited as text.
                    if let Some(at) = out.to_text {
                        self.formula_dialog.textbook = false;
                        to_text(ui, &self.formula_dialog.source, at);
                    }
                } else {
                    crate::ui::formula_editor::source_field(
                        ui,
                        text_id,
                        &mut self.formula_dialog.source,
                        4,
                        "z = z^2 + c",
                        &mut self.formula_dialog.completion,
                    );
                }
                ui.label(
                    egui::RichText::new(if self.formula_dialog.textbook {
                        tr!(formula_dialog_help_textbook)
                    } else {
                        tr!(formula_dialog_help_text)
                    })
                    .weak()
                    .small(),
                );
                if let Some(action) = crate::ui::formula_keypad::show(ui, &mut self.formula_dialog.tab) {
                    let ctx = ui.ctx().clone();
                    let typeset = self.formula_dialog.textbook;
                    match typeset.then(|| self.formula_dialog.editor.press(action)).flatten() {
                        // In Textbook mode a key is the editor's command (§4.8), the focus back on it.
                        Some(changed) => {
                            if changed {
                                self.formula_dialog.source = self.formula_dialog.editor.synced.clone();
                            }
                            ctx.memory_mut(|m| m.request_focus(book_id));
                        }
                        None => {
                            // Text mode's key, or one the typeset form has no command for (a
                            // comment): typed into the text, at the end of the caret's line.
                            if typeset {
                                self.formula_dialog.textbook = false;
                                let at = self.formula_dialog.editor.caret_line_end();
                                to_text(ui, &self.formula_dialog.source, at);
                            }
                            crate::ui::formula_keypad::press(&ctx, text_id, &mut self.formula_dialog.source, action);
                        }
                    }
                    self.formula_dialog.error = None;
                }
                match &check {
                    Ok(_) => {
                        // Plain words: the UI font has no check-mark glyph (it drew a box).
                        ui.label(egui::RichText::new(tr!(formula_dialog_reads)).small().color(ui.visuals().hyperlink_color));
                    }
                    Err(e) => {
                        // Typeset, the text's columns are nowhere to be seen: the line is underlined,
                        // and an empty box (which prints as `()`) is named as what it is.
                        let msg = match self.formula_dialog.textbook {
                            true if self.formula_dialog.editor.has_empty_box() => tr!(formula_dialog_empty_box),
                            true => tr!(formula_dialog_error_line, line = e.line, message = e.message.as_str()),
                            false => e.to_string(),
                        };
                        ui.colored_label(egui::Color32::from_rgb(0xE0, 0x6C, 0x60), msg);
                        // Another notation's name for a function (`ln`): one click writes the
                        // language's (`log`) in every such call. The language keeps one name each.
                        let fixes = crate::ui::formula_editor::other_spellings(&self.formula_dialog.source);
                        if !fixes.is_empty() {
                            let what: Vec<String> =
                                fixes.iter().map(|(name, ours)| tr!(formula_respell_pair, from = name, to = *ours)).collect();
                            if ui
                                .button(tr!(formula_respell, changes = what.join(", ")))
                                .on_hover_text(tr!(formula_respell_hover))
                                .clicked()
                            {
                                self.formula_dialog.source = crate::ui::formula_editor::respell(&self.formula_dialog.source);
                                self.formula_dialog.error = None;
                            }
                        }
                    }
                }
                if used > 0 {
                    ui.add_space(4.0);
                    egui::Grid::new("formula_params").num_columns(3).show(ui, |ui| {
                        for (i, (re, im)) in self.formula_dialog.params[..used].iter_mut().enumerate() {
                            ui.label(format!("p{}", i + 1));
                            use crate::ui::formula_sliders::fixed_field;
                            fixed_field(ui, egui::TextEdit::singleline(re).hint_text("re"), 140.0);
                            fixed_field(ui, egui::TextEdit::singleline(im).hint_text("im"), 140.0);
                            ui.end_row();
                        }
                    });
                    let view_kept = self.formula_dialog.view_for_apply().is_some();
                    let d = &mut self.formula_dialog;
                    // The ones a text can name: a slice's rows come after them.
                    let named: [bool; fractadyne_core::ir::parse::MAX_PARAMS] = std::array::from_fn(|i| reads[i]);
                    if crate::ui::formula_sliders::editor(ui, &mut d.source, &mut d.params, &named) {
                        d.error = None;
                        // A starting view goes with its text, sliders or not.
                        if let Some((src, _)) = d.loaded_view.as_mut().filter(|_| view_kept) {
                            *src = d.source.clone();
                        }
                    }
                }
                if let Ok(f) = &check {
                    ui.label(egui::RichText::new(crate::custom_formula::depth_note_for(f)).weak().small());
                }
                if let Some(e) = &self.formula_dialog.error {
                    ui.colored_label(egui::Color32::from_rgb(0xE0, 0x6C, 0x60), e);
                }
                ui.add_space(4.0);
                let compiling = self.formula_dialog.pending.is_some();
                ui.horizontal(|ui| {
                    apply = ui
                        .add_enabled(check.is_ok(), egui::Button::new(tr!(formula_apply)))
                        .on_hover_text(tr!(formula_dialog_apply_hover))
                        // Grayed while the formula does not read: why, as the check beside it says.
                        .on_disabled_hover_text(check.as_ref().err().map(|e| e.to_string()).unwrap_or_default())
                        .clicked();
                    // Always laid out, blank when idle, so the row does not reflow as it comes and
                    // goes. "Copied" while the formula is still the text Copy took.
                    let copied = self.formula_dialog.copied.as_deref() == Some(self.formula_dialog.source.as_str());
                    let note = if compiling {
                        tr!(formula_dialog_compiling)
                    } else if copied {
                        tr!(dlg_share_copied)
                    } else {
                        String::new()
                    };
                    ui.label(egui::RichText::new(note).weak().small());
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.formula_dialog.save_name)
                            .hint_text(tr!(formula_name_hint))
                            .desired_width(180.0),
                    );
                    // Saving under a name the library holds UPDATES that entry, and says so first.
                    let name = self.formula_dialog.save_name.trim();
                    let label = if !name.is_empty() && self.saved_formulas.iter().any(|f| f.name == name) {
                        tr!(formula_dialog_update_in_library)
                    } else {
                        tr!(formula_dialog_save_to_library)
                    };
                    save = ui
                        .add_enabled(check.is_ok(), egui::Button::new(format!("{} {label}", crate::icons::SAVE)))
                        .on_hover_text(tr!(formula_dialog_save_hover))
                        .on_disabled_hover_text(check.as_ref().err().map(|e| e.to_string()).unwrap_or_default())
                        .on_disabled_hover_text(tr!(formula_dialog_save_disabled_hover))
                        .clicked();
                    library = ui
                        .button(tr!(formula_dialog_library))
                        .on_hover_text(tr!(formula_dialog_library_hover))
                        .clicked();
                });
            });
        if copy {
            ctx.copy_text(clipboard_text(&self.formula_dialog.source, &self.formula_dialog.params[..used]));
            self.formula_dialog.copied = Some(self.formula_dialog.source.clone());
        }
        if let Some(e) = example.and_then(|i| crate::formula_library::collection().get(i)) {
            // Its name, not the entry last loaded's: saving an example must not update that entry.
            self.formula_dialog.load_entry(e);
        }
        if save {
            let name = self.formula_dialog.save_name.trim().to_string();
            let entry = self.dialog_formula_entry(&name);
            self.save_to_formula_library(entry);
        }
        if library {
            self.formula_library.open = true;
        }
        if apply {
            self.apply_dialog_formula();
        }
        self.formula_dialog.open = open;
    }
}
