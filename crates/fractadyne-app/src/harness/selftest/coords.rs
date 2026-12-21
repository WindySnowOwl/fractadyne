//! The self-test group `coords` (`--selftest-filter coords`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    pub(super) fn group_coords(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        // Exact dyadic rationals — the parabolic valley entrances.
        let exact: &[(&str, f64)] =
            &[("-3/4", -0.75), ("1/4", 0.25), ("-5/4", -1.25), ("(1+i)*(1-i)/2", 1.0)];
        let mut bad = Vec::new();
        for (src, want_v) in exact {
            match fractadyne_core::parse_bf(src) {
                Some(v) if fractadyne_core::to_f64(&v) == *want_v => {}
                Some(v) => bad.push(format!("{src} → {}", fractadyne_core::to_f64(&v))),
                None => bad.push(format!("{src} → rejected")),
            }
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Coords",
            name: "exact rational entry".into(),
            params: format!("{} expressions", exact.len()),
            result: if bad.is_empty() { "all exact".into() } else { bad.join("; ") },
            threshold: "bit-exact",
            pass: bad.is_empty(),
        });

        // The Pythagorean boundary point (37+16i)/100 — exactly on ∂M, both coordinates
        // non-terminating in binary. Parsed at a 1e60×-class precision floor, it must agree
        // with its decimal form far past f64, or it would be unusable at the depth it's for.
        let prec = fractadyne_core::precision_for_octaves(200);
        let (rok, iok, agree) =
            match fractadyne_core::parse_complex_prec("(37+16i)/100", prec) {
                Some((re, im)) => {
                    let dec = fractadyne_core::parse_bf_prec("0.37", prec);
                    let d = dec.map(|d| fractadyne_core::sub_f64(&re, &d, prec).abs());
                    (
                        (fractadyne_core::to_f64(&re) - 0.37).abs() < 1.0e-15,
                        (fractadyne_core::to_f64(&im) - 0.16).abs() < 1.0e-15,
                        d.unwrap_or(1.0),
                    )
                }
                None => (false, false, 1.0),
            };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Coords",
            name: "complex rational (37+16i)/100".into(),
            params: format!("{prec}-bit floor"),
            result: format!("re/im ok={rok}/{iok}, Δ vs decimal={agree:.1e}"),
            threshold: "both coords, Δ<1e-30",
            pass: rok && iok && agree < 1.0e-30,
        });

        // Malformed input must be REJECTED, never half-read into a wrong coordinate —
        // astro-float's own FromStr accepts "1 2" as 1, which is exactly the trap here.
        let malformed = ["1/0", "(37+16i/100", "1 2", "3/4x", "abc", "1e", "", "()"];
        let leaked: Vec<&str> = malformed
            .iter()
            .copied()
            .filter(|s| fractadyne_core::parse_bf(s).is_some())
            .collect();
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Coords",
            name: "malformed coordinates rejected".into(),
            params: format!("{} inputs", malformed.len()),
            result: if leaked.is_empty() {
                "all rejected".into()
            } else {
                format!("ACCEPTED: {leaked:?}")
            },
            threshold: "all rejected",
            pass: leaked.is_empty(),
        });

        // Functions, constants and powers (beta.17). Identities evaluated at the same
        // 1e60×-class floor must agree far past f64 — an expression typed at depth is
        // only useful if it carries the digits for that depth — and the refusal set
        // (branch-ambiguous powers, complex args to real functions, DoS-scale trig
        // arguments) must stay refused.
        let idents: &[(&str, &str)] = &[
            ("cos(pi/3)", "1/2"),
            ("sqrt(2)^2", "2"),
            ("root(-8,3)", "-2"),
            ("ln(e)", "1"),
            ("-1/2 + (1/4)*cos(pi/4)", "(sqrt(2)-4)/8"), // polar composition x0 + r·cos(θ)
        ];
        let mut bad = Vec::new();
        for (a, b) in idents {
            let d = match (
                fractadyne_core::parse_bf_prec(a, prec),
                fractadyne_core::parse_bf_prec(b, prec),
            ) {
                (Some(x), Some(y)) => fractadyne_core::sub_f64(&x, &y, prec).abs(),
                _ => 1.0,
            };
            if !(d < 1.0e-50) {
                bad.push(format!("{a} vs {b}: Δ={d:.1e}"));
            }
        }
        let refuse = ["2^i", "sin(i)", "root(-4,2)", "bogus(1)", "sin(1e999)"];
        let leaked: Vec<&str> = refuse
            .iter()
            .copied()
            .filter(|s| fractadyne_core::parse_complex_prec(s, 64).is_some())
            .collect();
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Coords",
            name: "expression functions & constants".into(),
            params: format!("{} identities, {} refusals, {prec}-bit floor", idents.len(), refuse.len()),
            result: if bad.is_empty() && leaked.is_empty() {
                "identities exact, all refused".into()
            } else {
                format!("{}{}", bad.join("; "), if leaked.is_empty() { String::new() } else { format!(" ACCEPTED: {leaked:?}") })
            },
            threshold: "Δ<1e-50, all refused",
            pass: bad.is_empty() && leaked.is_empty(),
        });

        // Full-precision decimal round-trip must be untouched by the expression path.
        let deep = fractadyne_core::deep_roundtrip_bits(4096);
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Coords",
            name: "deep decimal round-trip intact".into(),
            params: "4096-bit coordinate".into(),
            result: format!("{deep} bits agree"),
            threshold: "≥4000 bits",
            pass: deep >= 4000,
        });
    }
}
