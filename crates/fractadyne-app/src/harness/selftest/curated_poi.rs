//! The self-test group `curated-poi` (`--selftest-filter curated-poi`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- curated Navigate-menu landmarks: each must BE what it claims ----
    // Nothing else gates the FAMOUS / MISIUREWICZ_POI coordinate STRINGS, so a mistyped digit
    // would ship as a menu jump to blank space with no test to catch it. Re-derive each landmark
    // from its stored center: deep minibrot nuclei via `find_nucleus` (the period must match and
    // the solve must stay on the named atom), and the Misiurewicz points via `detect_misiurewicz`
    // (the (preperiod, period) written into the name). Cheap — a few shallow orbit walks plus one
    // 998-period nucleus solve — so it belongs in the default suite, not the opt-in tier.
    pub(super) fn group_curated_poi(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        // (a) Deep minibrot nuclei carried in FAMOUS (only the entries with a claimed period).
        let mut bad = Vec::new();
        for &(idx, seed_l2, want_p) in crate::FAMOUS_DEEP_NUCLEI {
            let (name, cx, cy, _mag) = crate::FAMOUS[idx];
            let (Some(x), Some(y)) =
                (fractadyne_core::parse_bf(cx), fractadyne_core::parse_bf(cy))
            else {
                bad.push(format!("{name}: center did not parse"));
                continue;
            };
            match fractadyne_core::find_nucleus(&[x.clone(), y.clone()], seed_l2, 0, 100_000) {
                Some(n) if n.period == want_p => {
                    // Landed on the atom we named, not some unrelated far component: the refined
                    // nucleus must sit within the atom's own width of the stored center.
                    let moved = (fractadyne_core::sub_f64(&n.cx, &x, 256).powi(2)
                        + fractadyne_core::sub_f64(&n.cy, &y, 256).powi(2))
                    .sqrt();
                    if moved > 2f64.powf(-seed_l2 + 2.0) {
                        bad.push(format!("{name}: p{} but moved {moved:.1e}", n.period));
                    }
                }
                Some(n) => bad.push(format!("{name}: period {} (want {want_p})", n.period)),
                None => bad.push(format!("{name}: no nucleus")),
            }
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Curated",
            name: "deep minibrot menu entries re-solve to their period".into(),
            params: format!("{} nucleus entries", crate::FAMOUS_DEEP_NUCLEI.len()),
            result: if bad.is_empty() { "all exact".into() } else { bad.join("; ") },
            threshold: "period matches, solve within one atom width",
            pass: bad.is_empty(),
        });

        // (b) Misiurewicz points of interest — the (k,p) is written into each name as "(k,p)".
        let mut mbad = Vec::new();
        for &(name, cx, cy, mag) in crate::MISIUREWICZ_POI {
            let want_kp: Option<(u32, u32)> = (|| {
                let inside = name.rsplit_once('(')?.1.split_once(')')?.0;
                let (a, b) = inside.split_once(',')?;
                Some((a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?))
            })();
            let Some((wk, wp)) = want_kp else {
                mbad.push(format!("{name}: name carries no (k,p)"));
                continue;
            };
            let (Some(x), Some(y)) =
                (fractadyne_core::parse_bf(cx), fractadyne_core::parse_bf(cy))
            else {
                mbad.push(format!("{name}: center did not parse"));
                continue;
            };
            // Select the pair whose feature is the size of the framed view (~4/mag tall, the
            // REFERENCE_HEIGHT convention), so a point can't be mistaken for a coarser feature
            // it sits inside.
            let span_l2 = (4.0_f64 / mag).log2();
            match fractadyne_core::detect_misiurewicz_at_scale(
                &x,
                &y,
                0,
                2_000,
                32,
                256,
                Some(span_l2),
            ) {
                Some((k, p)) if k == wk && p == wp => {}
                Some((k, p)) => mbad.push(format!("{name}: got ({k},{p})")),
                None => mbad.push(format!("{name}: not detected")),
            }
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Curated",
            name: "Misiurewicz menu entries re-derive their (k,p)".into(),
            params: format!("{} points", crate::MISIUREWICZ_POI.len()),
            result: if mbad.is_empty() { "all match".into() } else { mbad.join("; ") },
            threshold: "detected (preperiod,period) == name",
            pass: mbad.is_empty(),
        });
    }
}
