//! The orbit runner: `run_orbit` and its dispatch, the carrier and generic runners, the `reference_orbit_*` wrappers and `extend_reference_orbit`.

use super::*;

/// Append `Z_{n+1..max_iter}` (df64 samples) to `out`, which already holds `Z_0..Z_n`, iterating from
/// the running state `(zx, zy)` with previous iterate `(zpx, zpy)`. Returns the final [`OrbitTail`].
/// Shared by the fresh build and the extend path so both emit **byte-identical** samples. `fe`,
/// when present, also records each new iterate extended-range, as the pick's scoring walk does
/// (see [`CentreWalk`]).
#[allow(clippy::too_many_arguments)]
fn run_orbit(
    out: &mut Vec<[f32; 4]>,
    bit: u32,
    zx: BigFloat,
    zy: BigFloat,
    zpx: BigFloat,
    zpy: BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    n: u32,
    max_iter: u32,
    p: usize,
    probe: Option<&mut PeriodProbe<'_>>,
    fe: Option<&mut Vec<CFloatExp>>,
    julia: bool,
    masses: Option<&crate::masses::Masses>,
    v_out: Option<&mut Vec<[f32; 4]>>,
    trace: Option<&mut crate::optics::OpticsTrace>,
) -> OrbitTail {
    // No schedule with masses: it reckons the derivative of the fractal's own step, which the
    // masses' pull changes (design/masses.md §11).
    let sched = if n == 0 && masses.is_none() {
        start_sched(p, formula, &zx, &zy, julia)
    } else {
        None
    };
    dispatch_orbit(
        bit, out, zx, zy, zpx, zpy, cx, cy, formula, n, max_iter, p, probe, sched, fe, masses,
        v_out, trace,
    )
    .expect("a BackendChoice variant only exists when its backend is compiled in")
}

/// Run the orbit in the backend identified by `bit`. The ONE place the backend is chosen.
///
/// An unrecognized `bit` cannot arise from a fresh build (it comes from the selection, which is a
/// typed enum); it can only reach here from an [`OrbitTail`] tagged by a backend this binary does
/// not have. That is not reachable today — a tail never leaves the process — and if it ever
/// becomes reachable, falling back to a *different* backend would silently break the extend
/// contract, so it refuses instead (see the caller).
#[allow(clippy::too_many_arguments)]
fn dispatch_orbit(
    bit: u32,
    out: &mut Vec<[f32; 4]>,
    zx: BigFloat,
    zy: BigFloat,
    zpx: BigFloat,
    zpy: BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    n: u32,
    max_iter: u32,
    p: usize,
    probe: Option<&mut PeriodProbe<'_>>,
    sched: Option<SchedState>,
    fe: Option<&mut Vec<CFloatExp>>,
    masses: Option<&crate::masses::Masses>,
    v_out: Option<&mut Vec<[f32; 4]>>,
    trace: Option<&mut crate::optics::OpticsTrace>,
) -> Option<OrbitTail> {
    match bit {
        0 => Some(run_orbit_carrier::<BigFloat>(
            out, zx, zy, zpx, zpy, cx, cy, formula, n, max_iter, p, probe, sched, fe, masses,
            v_out, trace,
        )),
        // The masses' pull is computed in the carrier (`Masses::force_bf`): the generic loop, never
        // the backend's in-place one, which has no term for it.
        #[cfg(feature = "rug")]
        1 if masses.is_some() => Some(run_orbit_carrier::<rug::Float>(
            out, zx, zy, zpx, zpy, cx, cy, formula, n, max_iter, p, probe, sched, fe, masses,
            v_out, trace,
        )),
        #[cfg(feature = "rug")]
        1 => {
            // Prefer the backend's allocation-free loop where it has one; fall back to the generic
            // path otherwise, which is still MPFR — just allocating per operation. The two are held
            // byte-identical by the cross-backend matrix, which covers every formula id.
            let mut probe = probe;
            let mut fe = fe;
            let fast = crate::backend_rug::try_run_orbit_inplace(
                out, &zx, &zy, cx, cy, formula, n, max_iter, p, probe.as_deref_mut(), sched, fe.as_deref_mut(),
            );
            match fast {
                Some((tzx, tzy, escaped, sched)) => {
                    // The fast path bypasses `run_orbit_carrier`, which is where the observation
                    // is normally recorded -- so record it here, after the work, or the backend
                    // stamp silently under-reports whenever the fast path is the one that ran.
                    crate::backend::note_observed::<rug::Float>();
                    let (period, hints) = probe_outcome(probe);
                    Some(OrbitTail {
                        zx: tzx,
                        zy: tzy,
                        zpx,
                        zpy,
                        escaped,
                        period,
                        hints,
                        backend: <rug::Float as RefBackend>::BIT,
                        sched,
                        masses: None,
                    })
                }
                None => Some(run_orbit_carrier::<rug::Float>(
                    out, zx, zy, zpx, zpy, cx, cy, formula, n, max_iter, p, probe, sched, fe, None,
                    None, None,
                )),
            }
        }
        _ => None,
    }
}

/// Convert the carrier state into backend `B`, run the loop, convert the tail back.
///
/// **This is the only place a backend swap touches.** Dispatch is once per orbit build, and the
/// conversions are O(p) against `max_iter` bignum steps inside — free at any depth we render. For
/// `B = BigFloat` every conversion is a `clone`, so the result is the former hand-written loop's
/// output verbatim; [`OrbitTail`] therefore stays in the carrier type and an `extend` can resume
/// from a tail regardless of which backend produced it.
#[allow(clippy::too_many_arguments)]
fn run_orbit_carrier<B: RefBackend>(
    out: &mut Vec<[f32; 4]>,
    zx: BigFloat,
    zy: BigFloat,
    zpx: BigFloat,
    zpy: BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    n: u32,
    max_iter: u32,
    p: usize,
    mut probe: Option<&mut PeriodProbe<'_>>,
    sched: Option<SchedState>,
    fe: Option<&mut Vec<CFloatExp>>,
    masses: Option<&crate::masses::Masses>,
    v_out: Option<&mut Vec<[f32; 4]>>,
    trace: Option<&mut crate::optics::OpticsTrace>,
) -> OrbitTail {
    let ctx = B::ctx_for(p);
    let (bzx, bzy) = (B::from_carrier(&zx, ctx), B::from_carrier(&zy, ctx));
    let (bzpx, bzpy) = (B::from_carrier(&zpx, ctx), B::from_carrier(&zpy, ctx));
    let (bcx, bcy) = (B::from_carrier(cx, ctx), B::from_carrier(cy, ctx));
    let mut sched = Schedule::new(p, formula, to_f64(cx), to_f64(cy), sched);
    let pull = masses.map(|m| (m, p));
    let (zx, zy, zpx, zpy, escaped) = run_orbit_gen::<B>(
        out,
        bzx,
        bzy,
        bzpx,
        bzpy,
        &bcx,
        &bcy,
        formula,
        n,
        max_iter,
        ctx,
        probe.as_deref_mut(),
        &mut sched,
        fe,
        pull,
        v_out,
        trace,
    );
    // Stamp AFTER the work, not before: `crate::backend::status_line` is quoted by the startup
    // log, crash reports and every gate, and must report what ran rather than what was asked for.
    crate::backend::note_observed::<B>();
    let (period, hints) = probe_outcome(probe);
    OrbitTail {
        zx: zx.to_carrier(ctx),
        zy: zy.to_carrier(ctx),
        zpx: zpx.to_carrier(ctx),
        zpy: zpy.to_carrier(ctx),
        escaped,
        period,
        hints,
        backend: B::BIT,
        sched: sched.state(),
        masses: masses.cloned(),
    }
}

/// [`run_orbit`], generic over the arithmetic [`RefBackend`] — the loop that is `max_iter × step`
/// in bignum and dominates a deep frame (the blessed bench-matrix baseline puts it at 66% of
/// `deep-interior-1e148`). Returns the running state plus whether the orbit escaped.
///
/// The emitted samples come from [`RefBackend::to_f64_trunc`], **not** a library's own `to_f64`:
/// `crate::to_f64` truncates, and a round-to-nearest conversion would shift samples by ~1 ulp even
/// with a bit-identical bignum state. See `backend.rs` for the full contract.
#[allow(clippy::too_many_arguments)]
fn run_orbit_gen<B: RefBackend>(
    out: &mut Vec<[f32; 4]>,
    mut zx: B,
    mut zy: B,
    mut zpx: B,
    mut zpy: B,
    cx: &B,
    cy: &B,
    formula: u32,
    mut n: u32,
    max_iter: u32,
    ctx: B::Ctx,
    mut probe: Option<&mut PeriodProbe<'_>>,
    sched: &mut Schedule,
    mut fe: Option<&mut Vec<CFloatExp>>,
    masses: Option<(&crate::masses::Masses, usize)>,
    mut v_out: Option<&mut Vec<[f32; 4]>>,
    mut trace: Option<&mut crate::optics::OpticsTrace>,
) -> (B, B, B, B, bool) {
    let mut escaped = false;
    // THE MIRRORS AND LENSES (design/optics.md step 4): the hop from Z_n to the step's end, after the
    // masses' pull, at the build's precision; `trace` takes each step's meetings (t and s exact, which
    // element and root) for the GPU's difference step, which works out everything else again.
    let optics = masses
        .filter(|(m, _)| m.optics().active())
        .map(|(m, p)| (m.optics(), p));
    let escape2 = ref_escape2(formula);
    // THE MASSES' MOMENTUM (design/masses.md §17): v ← μ·v + Σ F(Z_n), Z_{n+1} = f(Z_n, c) + v, from
    // v₀ = 0. The velocity rides in Phoenix's previous-iterate slot (`zpx`, `zpy`, no formula with
    // masses has one), so the tail carries it to an extension; `v_out` takes V_{n+1} beside each
    // Z_{n+1}. At μ = 0 the step below is the masses' own, bit for bit.
    let momentum = match masses {
        Some((m, p)) if m.momentum() != 0.0 => Some(B::from_carrier(
            &BigFloat::from_f64(m.momentum(), p.max(64)),
            ctx,
        )),
        _ => None,
    };
    while n < max_iter {
        // The precision schedule's bits for this step (only the `z^d + c` families from 0 schedule).
        let ctx = if sched.active() { B::ctx_for(sched.bits() as usize) } else { ctx };
        let (mut nzx, mut nzy) = if formula == formula::PHOENIX {
            phoenix_step_gen(&zx, &zy, &zpx, &zpy, cx, cy, ctx)
        } else {
            step_gen(&zx, &zy, cx, cy, formula, ctx)
        };
        // The masses' pull at Z_n, added after the step (design/masses.md §2 point 2), at the
        // build's precision `p` and carried over exactly (`from_carrier` never rounds).
        if let Some((m, p)) = masses {
            let (fx, fy) = m.force_bf(&zx.to_carrier(ctx), &zy.to_carrier(ctx), p);
            let (fx, fy) = (B::from_carrier(&fx, ctx), B::from_carrier(&fy, ctx));
            match momentum.as_ref() {
                Some(mu) => {
                    let vx = zpx.fmul(mu, ctx).fadd(&fx, ctx);
                    let vy = zpy.fmul(mu, ctx).fadd(&fy, ctx);
                    nzx = nzx.fadd(&vx, ctx);
                    nzy = nzy.fadd(&vy, ctx);
                    if let Some(v) = v_out.as_deref_mut() {
                        let (xh, xl) = split_df64(vx.to_f64_trunc());
                        let (yh, yl) = split_df64(vy.to_f64_trunc());
                        v.push([xh, yh, xl, yl]);
                    }
                    zpx = vx;
                    zpy = vy;
                }
                None => {
                    nzx = nzx.fadd(&fx, ctx);
                    nzy = nzy.fadd(&fy, ctx);
                }
            }
        }
        if let Some((o, p)) = optics {
            let ((wx, wy), stages) = o.hop_hp(
                &zx.to_carrier(ctx),
                &zy.to_carrier(ctx),
                &nzx.to_carrier(ctx),
                &nzy.to_carrier(ctx),
                p,
            );
            nzx = B::from_carrier(&wx, ctx);
            nzy = B::from_carrier(&wy, ctx);
            if let Some(tr) = trace.as_deref_mut() {
                tr.push_step(&stages);
            }
        }
        if formula == formula::PHOENIX {
            // Shift z_prev ← z (before z ← z'); std::mem::replace avoids a bignum clone.
            zpx = std::mem::replace(&mut zx, nzx);
            zpy = std::mem::replace(&mut zy, nzy);
        } else {
            zx = nzx;
            zy = nzy;
        }
        let xv = zx.to_f64_trunc();
        let yv = zy.to_f64_trunc();
        out.push(pack_sample_or(xv, yv, || (zx.to_floatexp(), zy.to_floatexp())));
        if let Some(s) = fe.as_deref_mut() {
            s.push(CFloatExp { re: zx.to_floatexp(), im: zy.to_floatexp() });
        }
        n += 1;
        count_reference_step(n);
        if xv * xv + yv * yv > escape2 {
            escaped = true;
            break;
        }
        // Before the probe: a tail the probe stops at must still be ready for the next step.
        if sched.active() {
            sched.advance(CFloatExp { re: zx.to_floatexp(), im: zy.to_floatexp() }, xv, yv);
        }
        if let Some(pr) = probe.as_deref_mut() {
            if pr.step(xv, yv, || CFloatExp { re: zx.to_floatexp(), im: zy.to_floatexp() }) {
                break;
            }
        }
    }
    (zx, zy, zpx, zpy, escaped)
}

/// As [`reference_orbit`], but also returns the full-precision [`OrbitTail`] so the orbit can be
/// resumed/extended later (see [`extend_reference_orbit`]).
pub fn reference_orbit_t(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_t_in(crate::backend::selected(), z0x, z0y, cx, cy, formula, max_iter, p)
}

/// As [`reference_orbit_t`], but in an **explicitly named** backend rather than the session's
/// selection.
///
/// The selection is a process-wide one-shot — right for an application, useless for the two things
/// that most need to compare backends: a bit-identity test and a cost A/B, both of which must run
/// both arithmetics in ONE process to be free of build and machine confounds. Those are exactly
/// the measurements a second backend has to justify itself with, so the capability is part of the
/// API rather than a test-only back door.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_t_in(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_t_rec(
        backend, z0x, z0y, cx, cy, formula, max_iter, p, None, false, None, None, None,
    )
}

/// [`reference_orbit_t`] for a JULIA view: `Z_0` is the reference point, `c` the Julia constant,
/// and the precision schedule follows `dZ/dZ_0` (the view's pixels vary the start). The c-plane
/// entry cannot tell a Julia view from `Z_0 ≠ 0`, so the caller names the plane.
pub fn reference_orbit_julia_t(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_julia_t_in(crate::backend::selected(), z0x, z0y, cx, cy, formula, max_iter, p)
}

/// [`reference_orbit_julia_t`] in an explicitly named backend, for the cross-backend identity
/// suite (see [`reference_orbit_t_in`]). Not part of the app-facing API.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_julia_t_in(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_t_rec(
        backend, z0x, z0y, cx, cy, formula, max_iter, p, None, true, None, None, None,
    )
}

/// [`reference_orbit_t`] (or [`reference_orbit_julia_t`] with `julia`) with the masses' pull added
/// to every step (design/masses.md step 4): `Z_{n+1} = f(Z_n, c) + Σ F(Z_n)`, the pull in arbitrary
/// precision at `p` bits ([`crate::masses::Masses::force_bf`]). Every step at full precision (no
/// schedule: it reckons the fractal's own derivative), and the tail keeps the masses, so
/// [`extend_reference_orbit`] continues the same map. Masses that move no orbit build the plain
/// orbit, bit for bit.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_masses_t(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    masses: &crate::masses::Masses,
    max_iter: u32,
    p: usize,
    julia: bool,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    let (orbit, len, tail, _) =
        reference_orbit_masses_vt(z0x, z0y, cx, cy, formula, masses, max_iter, p, julia);
    (orbit, len, tail)
}

/// [`reference_orbit_masses_t`] and, with the masses' momentum (design/masses.md §17), the velocity
/// beside each sample: `V_0 = 0, V_1..`, one for each `Z_n`, df32 as Z's are (`[re hi, im hi, re
/// lo, im lo]`). Empty without momentum.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_masses_vt(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    masses: &crate::masses::Masses,
    max_iter: u32,
    p: usize,
    julia: bool,
) -> (Vec<[f32; 4]>, u32, OrbitTail, Vec<[f32; 4]>) {
    let (orbit, len, tail, v, _) =
        reference_orbit_masses_ovt(z0x, z0y, cx, cy, formula, masses, max_iter, p, julia);
    (orbit, len, tail, v)
}

/// [`reference_orbit_masses_vt`] and, with mirrors or lenses (design/optics.md step 4), what each step's
/// hop met ([`crate::optics::OpticsTrace`]: `start` one longer than the steps); empty without.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_masses_ovt(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    masses: &crate::masses::Masses,
    max_iter: u32,
    p: usize,
    julia: bool,
) -> (
    Vec<[f32; 4]>,
    u32,
    OrbitTail,
    Vec<[f32; 4]>,
    crate::optics::OpticsTrace,
) {
    let masses = Some(masses).filter(|m| m.active());
    let mut v = Vec::new();
    let sink = masses.filter(|m| m.momentum() != 0.0).map(|_| {
        v.reserve(max_iter as usize + 1);
        v.push([0.0; 4]); // V_0
        &mut v
    });
    let mut trace = crate::optics::OpticsTrace::default();
    let trace_sink = masses.filter(|m| m.optics().active()).map(|_| &mut trace);
    let (orbit, len, tail) = reference_orbit_t_rec(
        crate::backend::selected(),
        z0x,
        z0y,
        cx,
        cy,
        formula,
        max_iter,
        p,
        None,
        julia,
        masses,
        sink,
        trace_sink,
    );
    (orbit, len, tail, v, trace)
}

/// [`reference_orbit_t_in`] that can also record the orbit extended-range into `fe`
/// (`Z_0..=Z_len−1`, as [`orbit_length_in`]'s sink does), and add the masses' pull to every step,
/// recording the momentum's velocity into `v_out` (which holds `V_0`).
#[allow(clippy::too_many_arguments)]
fn reference_orbit_t_rec(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    mut fe: Option<&mut Vec<CFloatExp>>,
    julia: bool,
    masses: Option<&crate::masses::Masses>,
    v_out: Option<&mut Vec<[f32; 4]>>,
    trace: Option<&mut crate::optics::OpticsTrace>,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    let bit = backend.bit();
    let mut out = Vec::with_capacity(max_iter as usize + 1);
    let zx = z0x.clone();
    let zy = z0y.clone();
    // Previous iterate, for Phoenix's two-term recurrence (unused by other formulas). Starts at 0.
    let zpx = BigFloat::from_f64(0.0, p);
    let zpy = BigFloat::from_f64(0.0, p);
    let (xh, xl) = split_df64(to_f64(&zx));
    let (yh, yl) = split_df64(to_f64(&zy));
    out.push([xh, yh, xl, yl]); // Z_0
    if let Some(s) = fe.as_deref_mut() {
        s.push(CFloatExp { re: bf_to_floatexp(&zx), im: bf_to_floatexp(&zy) });
    }
    let tail = run_orbit(
        &mut out, bit, zx, zy, zpx, zpy, cx, cy, formula, 0, max_iter, p, None, fe, julia, masses,
        v_out, trace,
    );
    let len = out.len() as u32;
    (out, len, tail)
}

/// [`reference_orbit_t`] that stops where the orbit closes on itself ([`OrbitPeriod`]), for a
/// view `2^log2_span` across: the returned samples are then `Z_0..=Z_period` and the tail
/// carries the period. Mandelbrot from `Z_0 = 0` only (the derivative the probe carries is
/// `d/dc` of `z² + c`); anything else is the plain build.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_periodic(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    log2_span: f64,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_periodic_in(crate::backend::selected(), z0x, z0y, cx, cy, formula, max_iter, p, log2_span)
}

/// [`reference_orbit_periodic`] in an explicitly named backend (see [`reference_orbit_t_in`]).
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_periodic_in(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    log2_span: f64,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_periodic_until_in(backend, z0x, z0y, cx, cy, formula, max_iter, p, log2_span, None, None)
}

/// [`reference_orbit_periodic`] whose cap can be lowered WHILE it runs: the build stops after
/// `stop_at` steps if that comes first, exactly where a build capped there stops. A `--render`
/// starts its reference before the GPU exists and so before it knows the device's orbit cap; when
/// that cap turns out smaller, the running build is told it rather than discarded and built again
/// (a 1e30000 minibrot built its 220 s reference twice, in parallel). Mandelbrot from `Z_0 = 0`
/// only — the probe is what watches the cap; other builds ignore it.
///
/// `fe`, when present, also records the orbit extended-range — exactly the samples the pick's
/// phase 2 records walking the same point at the same precision (see [`CentreWalk`]), so the
/// pick can take the center's walk from this build instead of walking it again.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_periodic_until(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    log2_span: f64,
    stop_at: Option<&std::sync::atomic::AtomicU32>,
    fe: Option<&mut Vec<CFloatExp>>,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    let backend = crate::backend::selected();
    reference_orbit_periodic_until_in(backend, z0x, z0y, cx, cy, formula, max_iter, p, log2_span, stop_at, fe)
}

#[allow(clippy::too_many_arguments)]
fn reference_orbit_periodic_until_in(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    log2_span: f64,
    stop_at: Option<&std::sync::atomic::AtomicU32>,
    mut fe: Option<&mut Vec<CFloatExp>>,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    if formula != formula::MANDELBROT || !z0x.is_zero() || !z0y.is_zero() {
        return reference_orbit_t_rec(
            backend, z0x, z0y, cx, cy, formula, max_iter, p, fe, false, None, None, None,
        );
    }
    let mut probe = PeriodProbe::new(log2_span);
    probe.stop_at = stop_at;
    let mut out = Vec::new();
    out.push([0.0f32; 4]); // Z_0 = 0
    if let Some(s) = fe.as_deref_mut() {
        s.push(CFloatExp { re: FloatExp::ZERO, im: FloatExp::ZERO });
    }
    let zero = BigFloat::from_f64(0.0, p);
    let tail = run_orbit(
        &mut out,
        backend.bit(),
        zero.clone(),
        zero.clone(),
        zero.clone(),
        zero,
        cx,
        cy,
        formula,
        0,
        max_iter,
        p,
        Some(&mut probe),
        fe,
        false,
        None,
        None,
        None,
    );
    let len = out.len() as u32;
    (out, len, tail)
}

/// Extend a previously-built (truncated) orbit to a larger `max_iter` **without recomputing the
/// shared prefix**. `prefix` = the cached `Z_0..Z_k` samples; `tail` = the full-precision running
/// state at `Z_k` from [`reference_orbit_t`]. **Requires the identical `(cx, cy, formula, p)`** the
/// prefix was built with — then the result is byte-identical to a fresh `reference_orbit` to
/// `max_iter`. If the cached orbit already escaped (a complete reference) or is already long enough,
/// it is returned unchanged. An orbit built with masses continues with the tail's masses (and the
/// momentum's velocity, which the tail carries); it records no V samples (design/masses.md §17: the
/// app builds a reference with masses afresh, never by extension).
pub fn extend_reference_orbit(
    prefix: &[[f32; 4]],
    tail: &OrbitTail,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    let n = prefix.len().saturating_sub(1) as u32; // last cached sample is Z_n
    // A periodic orbit is the whole orbit. A caller whose view the period is NOT valid for
    // clears `tail.period` first, and then this continues the true orbit like any other.
    if tail.escaped || tail.period.is_some() || prefix.is_empty() || n >= max_iter {
        return (prefix.to_vec(), prefix.len() as u32, tail.clone());
    }
    let mut out = Vec::with_capacity(max_iter as usize + 1);
    out.extend_from_slice(prefix);
    // ⚠`tail.backend`, NOT the current selection. This function promises a result byte-identical
    // to a fresh build, and the only way to keep that across a mid-session backend switch is to
    // finish the orbit in the arithmetic that started it.
    let extended = dispatch_orbit(
        tail.backend,
        &mut out,
        tail.zx.clone(),
        tail.zy.clone(),
        tail.zpx.clone(),
        tail.zpy.clone(),
        cx,
        cy,
        formula,
        n,
        max_iter,
        p,
        None,
        tail.sched,
        None,
        tail.masses.as_ref(),
        None,
        None,
    );
    let Some(new_tail) = extended else {
        // The prefix was built by a backend this binary does not have. Finishing it in a different
        // arithmetic would break the byte-identity contract silently, so decline instead: the
        // caller sees a short orbit, which is an outcome it already handles (escaped / long
        // enough), and can rebuild from scratch.
        return (prefix.to_vec(), prefix.len() as u32, tail.clone());
    };
    let len = out.len() as u32;
    (out, len, new_tail)
}
