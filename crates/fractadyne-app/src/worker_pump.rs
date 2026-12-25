//! The GPU worker pump: dispatching samples and settings to the worker cards and releasing their jobs.

use super::*;

/// `--render … --gpus SPEC` on this command line (`FractadyneApp::open_export_cards`).
pub(crate) fn args_have_render_gpus() -> bool {
    // The EXPANDED arguments (`effective_args`): `--gpus` in an `@file` was ignored without a word.
    let args = effective_args();
    args.iter().any(|a| a == "--render") && args.iter().any(|a| a == crate::farm::local::FLAG)
}

impl FractadyneApp {
    /// Forget view `view`'s worker samples: a run starts or stops. The job in flight, if it is this
    /// view's, is canceled; its answer arrives under the old run id and is dropped.
    pub(crate) fn accum_worker_reset(&mut self, view: usize) {
        let job = self.perf.accum_worker_stop(view);
        self.cancel_worker_job(job);
    }

    /// Cancels the worker's job (view, run), if there is one.
    pub(crate) fn cancel_worker_job(&self, job: Option<(usize, u64)>) {
        if let (Some((v, run)), Some(w)) = (job, &self.gpu_worker) {
            w.cancel(v, run);
        }
    }

    /// Give the worker its next sample of view `view`'s run, when it is idle and the run has a
    /// settled frame to render from.
    pub(crate) fn dispatch_worker_sample(&mut self, view: usize) {
        if self.perf.worker_job.is_some()
            || self.perf.accum_template[view].is_none()
            || !self.gpu_worker.as_ref().is_some_and(|w| w.alive())
            || !self.perf.worker_may(view)
        {
            return;
        }
        // Test hook: `FRACTADYNE_WORKER_SHADOW=1` keeps the worker rendering (sample 1, again and
        // again) but throws its samples away, so this device renders all of them: the converged
        // image must then equal a run without a worker, or the worker's load alone moves it.
        let shadow = std::env::var_os("FRACTADYNE_WORKER_SHADOW").is_some();
        // A reference over the second device's budget stays on the window's card alone: every
        // sample would copy it there again (`gpu_worker::reference_budget`).
        let bytes = gpu_worker::reference_bytes(self.perf.accum_template[view].as_ref().expect("checked above"));
        if bytes > self.worker_ref_budget {
            let run = self.perf.accum_run[view];
            if self.perf.worker_budget_note[view] != run {
                self.perf.worker_budget_note[view] = run;
                diag::log_line(
                    "worker",
                    &format!(
                        "view {view}: the reference ({} MB) is over the second device's budget ({} MB) — this card renders every sample",
                        bytes >> 20,
                        self.worker_ref_budget >> 20
                    ),
                );
            }
            return;
        }
        let Some(index) = (if shadow { Some(1) } else { self.accum_take_index(view) }) else { return };
        let mut req = crate::render::params_to_request_exact(
            self.perf.accum_template[view].as_ref().expect("checked above"),
            accum_jitter_seq(index),
        );
        req.aa_sample = index;
        // Short passes, as for its motion refreshes: the second device may share a card with the
        // window or the desktop, and one pass is one draw the GPU does not interrupt.
        req.pass_ms = Some(crate::tunables::cost().worker_pass_ms);
        let run = self.perf.accum_run[view];
        let job = gpu_worker::Job { view, run, index, req };
        if self.gpu_worker.as_ref().is_some_and(|w| w.submit(job)) {
            self.perf.worker_job = Some((view, run, index));
        } else if !shadow {
            self.perf.accum_free[view].push(index); // this device renders it instead
        }
    }

    /// Apply Settings ▸ Rendering ▸ Second graphics card (`RenderConfig::worker_gpu`) once per frame:
    /// when the card it names changes, stop the worker and open the new one OFF the UI thread
    /// (enumerating and opening a device takes a moment), adopting it when it is ready. A lost
    /// worker is not reopened until the setting changes (`WorkerState::Lost`): a dying device must
    /// not be retried in a loop. `--worker-gpu` pins the worker, and the setting is then left alone.
    /// Off for tasks other than `--shot`, the same stance as `accumulation_allowed`: harnesses stay
    /// on one GPU whatever the session says.
    pub(crate) fn drive_worker_setting(&mut self, ctx: &egui::Context) {
        if self.worker_pinned {
            return;
        }
        let Some(window) = self.render_state.as_ref().map(|r| r.adapter.get_info()) else { return };
        let want = if self.dialogs.second_device_prompt.is_some() {
            // Asked whether to keep the device that may have ended the last session: not until
            // answered, or a fault that recurs at once would end this one before the answer.
            String::new()
        } else if !launched_as_task() {
            gpu_worker::setting_spec(&self.render_cfg.worker_gpu)
        } else if self.harness.shot.is_some() {
            // A harness keeps one GPU unless the session CHOSE a second device: the default must not
            // change what a run measures or the images it writes.
            gpu_worker::explicit_spec(&self.render_cfg.worker_gpu)
        } else {
            String::new()
        };
        if self.worker_for.as_deref() != Some(want.as_str()) {
            if let Some(w) = self.gpu_worker.take() {
                diag::log_line("worker", &format!("stopping the worker GPU ({}): the setting changed", w.name));
                self.release_worker_job();
            }
            self.worker_start_rx = None; // a device still opening is dropped when its answer cannot be sent
            self.worker_for = Some(want.clone());
            if want.is_empty() {
                self.worker_state = gpu_worker::WorkerState::Off;
                diag::set_second_device(None);
            } else {
                // Named before it opens: opening a device is one of the things that can fail hard.
                diag::set_second_device(Some(&if want == gpu_worker::SAME_CARD {
                    format!("same card, {}", window.name)
                } else {
                    format!("card {want}")
                }));
                let (tx, rx) = std::sync::mpsc::channel();
                let backends = crate::gpu_choice::backends() & eframe::wgpu::Backends::VULKAN;
                // The answer is read in a frame: wake one, or an app already waiting for input
                // reads it only at the next input (55 s in a launch left alone, 2026-11-01).
                let wake = ctx.clone();
                render::spawn_named("fd-gpu-worker-open", move || {
                    let _ = tx.send(gpu_worker::Worker::spawn_on(&want, &window, backends));
                    wake.request_repaint();
                });
                self.worker_start_rx = Some(rx);
                self.worker_state = gpu_worker::WorkerState::Starting;
            }
        }
        if let Some(rx) = &self.worker_start_rx {
            match rx.try_recv() {
                Ok(Ok(w)) => {
                    let same_card = self.worker_for.as_deref() == Some(gpu_worker::SAME_CARD);
                    // The diagnostics name it in English; the Second GPU window in the language in use.
                    let (name, shown) = if same_card {
                        (
                            format!("same card, {}", w.name),
                            tr!(app_worker_same_card, name = w.name.as_str()),
                        )
                    } else {
                        (w.name.clone(), w.name.clone())
                    };
                    diag::set_second_device(Some(&name));
                    self.worker_ref_budget = Self::worker_budget_for(&w, same_card);
                    self.worker_state = gpu_worker::WorkerState::Running(shown);
                    self.gpu_worker = Some(w);
                    self.worker_start_rx = None;
                }
                Ok(Err(e)) => {
                    diag::log_line("worker", &format!("no worker GPU: {e}"));
                    diag::set_second_device(None);
                    self.worker_state = gpu_worker::WorkerState::Failed(e);
                    self.worker_start_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    diag::set_second_device(None);
                    self.worker_state = gpu_worker::WorkerState::Failed(tr!(app_worker_thread_stopped));
                    self.worker_start_rx = None;
                }
            }
        }
    }

    /// Size the reference the second device `w` may copy (`gpu_worker::reference_budget`) from its
    /// card's memory. Test hook: `FRACTADYNE_WORKER_REF_BUDGET_MB=n` sets it.
    pub(crate) fn worker_budget_for(w: &gpu_worker::Worker, same_card: bool) -> u64 {
        let vram = crate::sysinfo::gpu_vram_bytes(Some(&w.adapter));
        let hook = std::env::var_os("FRACTADYNE_WORKER_REF_BUDGET_MB")
            .map(|_| crate::tunables::env_parse::<u64>("FRACTADYNE_WORKER_REF_BUDGET_MB", 0))
            .filter(|mb| *mb > 0);
        let budget = hook.map_or_else(|| gpu_worker::reference_budget(vram, same_card), |mb| mb << 20);
        diag::log_line(
            "worker",
            &format!(
                "the second device may copy a reference of up to {} MB ({}{}{})",
                budget >> 20,
                if vram > 0 { format!("card memory {} MB", vram >> 20) } else { "card memory unknown".to_string() },
                if same_card { ", shared with the window" } else { "" },
                if hook.is_some() { "; set by FRACTADYNE_WORKER_REF_BUDGET_MB" } else { "" },
            ),
        );
        budget
    }

    /// Open the cards `--render … --gpus SPEC` names beside the window's (`export_extra`). Vulkan
    /// only, as the setting opens them. A card that will not open is logged and left out.
    pub(crate) fn open_export_cards(&mut self, window: &eframe::wgpu::AdapterInfo) {
        let args = effective_args();
        let Some(spec) = args.windows(2).find(|w| w[0] == crate::farm::local::FLAG).map(|w| w[1].clone()) else { return };
        let gpus = match crate::farm::local::parse_gpus(&spec) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("fractadyne: {e}");
                crate::exit(2);
            }
        };
        let cards: Vec<(usize, String)> = crate::gpu_choice::list()
            .iter()
            .enumerate()
            .filter(|(_, r)| r.is_hardware() && r.backend == eframe::wgpu::Backend::Vulkan)
            .map(|(i, r)| (i + 1, r.name.clone()))
            .collect();
        let backends = crate::gpu_choice::backends() & eframe::wgpu::Backends::VULKAN;
        for k in gpu_worker::export_extra_cards(&gpus, &cards, &window.name) {
            match gpu_worker::open_headless(&k.to_string(), window, backends, "fractadyne.export") {
                Ok(h) => {
                    diag::log_line("render", &format!("--gpus: card {k} ({}) renders beside the window's ({})", h.name, window.name));
                    self.export_extra.push(h);
                }
                Err(e) => diag::log_line("render", &format!("--gpus: card {k} left out: {e}")),
            }
        }
        if self.export_extra.is_empty() {
            diag::log_line("render", &format!("--gpus {spec}: no card beside the window's — rendering on one"));
        }
    }

    /// The worker's in-flight sample goes back to the window's card when the worker goes away, and
    /// its motion refreshes are forgotten.
    fn release_worker_job(&mut self) {
        if let Some((v, r, i)) = self.perf.worker_job.take() {
            if r == self.perf.accum_run[v] {
                self.perf.accum_free[v].push(i);
            }
        }
        self.perf.live_job = [None, None];
        self.perf.live_ready = [None, None];
    }

    /// Collect the worker's finished jobs: a current run's sample waits to fold; a failed or
    /// canceled one gives its index back; an old run's is dropped. A lost worker is dropped.
    pub(crate) fn pump_worker(&mut self) {
        self.pump_live();
        let Some(w) = self.gpu_worker.as_ref() else { return };
        while let Some(d) = w.try_recv() {
            if self.perf.worker_job.is_some_and(|(v, r, i)| (v, r, i) == (d.view, d.run, d.index)) {
                self.perf.worker_job = None;
            }
            let current = d.run == self.perf.accum_run[d.view] && self.perf.accum_active[d.view];
            if !current || std::env::var_os("FRACTADYNE_WORKER_SHADOW").is_some() {
                continue;
            }
            match d.sample {
                Some(s) => {
                    // The sample's identity (FNV-1a over its floats' bits): the same index of the
                    // same run renders the same bytes on any run, so two logs can be compared.
                    let hash = s.rgba.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, v| {
                        (h ^ u64::from(v.to_bits())).wrapping_mul(0x0000_0100_0000_01b3)
                    });
                    // Per sample, so behind the trace: 5 of every 24-sample run, and most of the
                    // supersampling share of a worker session's log (W10, 2026-10-16).
                    if crate::diag::trace_on("accum") {
                        crate::diag::trace(
                            "accum",
                            format!(
                                "view {}: sample {} rendered on the worker GPU in {:.0} ms (#{hash:016x})",
                                d.view, d.index, d.ms
                            ),
                        );
                    }
                    self.perf.accum_ext_ready[d.view].push(s);
                }
                None => match d.err {
                    None => self.perf.accum_free[d.view].push(d.index),
                    Some(e) => {
                        if self.perf.worker_failed(d.view, d.index) {
                            crate::diag::log_line(
                                "worker",
                                &format!("sample {} failed on the worker GPU: {e}; this card renders the rest of the picture's samples", d.index),
                            );
                        }
                    }
                },
            }
        }
        if !w.alive() {
            crate::diag::log_line("worker", &format!("dropping the worker GPU ({}) — one GPU from here", w.name));
            crate::diag::set_second_device(None);
            self.worker_state = gpu_worker::WorkerState::Lost(w.name.clone());
            self.release_worker_job();
            self.gpu_worker = None;
        }
    }
}
