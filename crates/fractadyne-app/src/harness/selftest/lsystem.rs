//! The self-test group `lsystem` (`--selftest-filter lsystem`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- L-systems (design/lsystems.md): the culling walk draws what the naive way (build
    // the word, run a turtle) draws, for every system in the library; at its home view it
    // draws no more than its pixels allow; and the segment pass covers what its model says,
    // texel for texel. ----
    pub(super) fn group_lsystem(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use fractadyne_core::lsystem::{self as ls, library, reference};
        let (mut compared, mut bad, mut worst) = (0usize, Vec::new(), 0.0f64);
        let mut heavy = Vec::new();
        let mut systems = 0;
        for e in library::SYSTEMS {
            let Ok(s) = e.system() else {
                bad.push(format!("{}: does not parse", e.name));
                continue;
            };
            // (Parametric and context-sensitive systems are built as words: the next check.)
            if s.expanded.is_some() {
                continue;
            }
            let t = ls::Tables::new(&s);
            // The highest order up to 6 that draws, small enough to build the word for.
            let Some(order) = (1..=6u32).rev().find(|&n| (1.0..=50_000.0).contains(&t.axiom_entry(n).n)) else { continue };
            systems += 1;
            // A pixel a step, so the tolerance below is in steps.
            let u = t.step(order);
            let view = ls::View { centre: [0.0, 0.0], upp: u[0].hypot(u[1]), size: [f64::INFINITY; 2], margin: 0.0 };
            let mut walked = Vec::new();
            ls::walk(&t, &view, &ls::WalkOptions { order, lod_px: 0.0, budget: u64::MAX }, &mut |g| walked.push(*g));
            let word = reference::expand(&s, order, 2_000_000).unwrap_or_default();
            let want = reference::draw(&s, &word, [0.0, 0.0], [u[0] / view.upp, u[1] / view.upp]);
            compared += want.len();
            if walked.len() != want.len() {
                bad.push(format!("{} order {order}: {} segments, the reference {}", e.name, walked.len(), want.len()));
                continue;
            }
            for (g, w) in walked.iter().zip(&want) {
                let d = (g.a[0] - w.a[0]).abs().max((g.a[1] - w.a[1]).abs()).max((g.b[0] - w.b[0]).abs()).max((g.b[1] - w.b[1]).abs());
                worst = worst.max(d);
                if d > 1e-6 || g.index != w.index || g.depth != w.depth || g.colour != w.colour {
                    bad.push(format!("{} order {order}: segment {} differs by {d:.2e}", e.name, g.index));
                    break;
                }
            }
            // The home view at the order that follows the zoom: at most 4 segments a pixel.
            let home = ls::framing_order(&t, 20_000.0);
            if let Some(b) = ls::bounds(&t, home, 1 << 22) {
                let upp = ((b[2] - b[0]).max(b[3] - b[1]) / 600.0).max(1e-12);
                let size = [(b[2] - b[0]) / upp + 2.0, (b[3] - b[1]) / upp + 2.0];
                let v = ls::View { centre: [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], upp, size, margin: 1.0 };
                let order = t.auto_order(1.0 / upp, 3.0).unwrap_or_else(|| s.order.unwrap_or(6)).min(t.max_depth);
                let stats = ls::walk(&t, &v, &ls::WalkOptions { order, lod_px: 1.5, budget: 20_000_000 }, &mut |_| {});
                if stats.segments as f64 > 4.0 * size[0] * size[1] {
                    heavy.push(format!("{}: {} segments for {:.0} pixels", e.name, stats.segments, size[0] * size[1]));
                }
            }
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "L-system",
            name: "the culling walk draws what the naive turtle draws".into(),
            params: format!("{systems} library systems, order ≤ 6, {} segments", crate::commas(&compared.to_string())),
            result: if bad.is_empty() { format!("all equal; worst end-point difference {worst:.1e} px") } else { bad.join("; ") },
            threshold: "same segments, in order, ends within 1e-6 px",
            pass: bad.is_empty() && compared > 0,
        });
        // Parametric and context-sensitive systems: the words The Algorithmic Beauty of Plants
        // prints (equation 1.7, Figure 1.34) and works through (the signal of Figure 1.30), and
        // Hogeweg and Hesper's plant (Figure 1.31a) worked by hand from its productions.
        {
            let cases: [(&str, &str, u32, &str); 3] = [
                (
                    "ABOP 1.7",
                    "angle 90\naxiom B(2)A(4,4)\nA(x,y) : y <= 3 = A(x*2, x+y)\nA(x,y) : y > 3 = B(x)A(x/y, 0)\n\
                         B(x) : x < 1 = C\nB(x) : x >= 1 = B(x-1)\n",
                    4,
                    "CB(1)A(8,7)",
                ),
                ("ABOP 1.30a", "angle 45\nignore +-\naxiom b[+a]a[-a]a[+a]a\nb < a = b\n", 2, "b[+b]b[-b]b[+a]a"),
                (
                    "ABOP 1.31a",
                    "angle 22.5\nignore +-F\naxiom F1F1F1\n0 < 0 > 0 = 0\n0 < 0 > 1 = 1[+F1F1]\n0 < 1 > 0 = 1\n\
                         0 < 1 > 1 = 1\n1 < 0 > 0 = 0\n1 < 0 > 1 = 1F1\n1 < 1 > 0 = 0\n1 < 1 > 1 = 0\n\
                         * < + > * = -\n* < - > * = +\n",
                    5,
                    "F1F1F1F1[-F0F1]F1",
                ),
            ];
            let mut wrong = Vec::new();
            for (name, text, order, want) in cases {
                let got = ls::LSystem::parse(text).ok().and_then(|s| {
                    let e = s.expanded.clone()?;
                    Some(ls::expand::expand(&s, &e, order, ls::EXPAND_BUDGET).word.text())
                });
                if got.as_deref() != Some(want) {
                    wrong.push(format!("{name} at {order}: {got:?}, not {want}"));
                }
            }
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "L-system",
                name: "parametric and context-sensitive systems derive as ABOP prints them".into(),
                params: "equation 1.7 at 4, Figure 1.30a at 2, Figure 1.31a at 5".into(),
                result: if wrong.is_empty() { "all three words as printed".into() } else { wrong.join("; ") },
                threshold: "the same words, module for module",
                pass: wrong.is_empty(),
            });
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "L-system",
            name: "a home view costs what its pixels cost".into(),
            params: "every library system framed at 600 px, the order that follows the zoom".into(),
            result: if heavy.is_empty() { "all within 4 segments a pixel".into() } else { heavy.join("; ") },
            threshold: "≤ 4 segments a pixel",
            pass: heavy.is_empty(),
        });
        // Unlimited zoom (phase 3): the Koch curve zoomed 3^100 (5e47×) about its END — where
        // the coordinates are 1 − 3^-100 and every bit counts — is the Koch curve again, 100
        // orders up, segment for segment.
        {
            let s = library::find("Koch curve").expect("in the library").system().expect("parses");
            let t = ls::Tables::new(&s);
            let (n, k, size) = (6u32, 100u32, [300.0, 200.0]);
            let upp: f64 = 0.3 / 300.0;
            let mut shallow = Vec::new();
            ls::walk(&t, &ls::View { centre: [0.8, 0.05], upp, size, margin: 1.5 }, &ls::WalkOptions { order: n, lod_px: 0.0, budget: u64::MAX }, &mut |g| shallow.push(*g));
            let upp_log2 = upp.log2() - f64::from(k) * 3f64.log2();
            let p = ls::deep_precision(&t, n + k, upp_log2, 1.0);
            let result = ls::BigTables::new(&s, &t, p, n + k).map(|bt| {
                // The center exactly, as the coordinate field reads an expression.
                let expr = |s: String| fractadyne_core::parse_bf_prec(&s, p).expect("an expression");
                let cx = expr(format!("1 - 0.2*3^-{k}"));
                let cy = expr(format!("0.05*3^-{k}"));
                let view = ls::DeepView { centre: [cx, cy], upp_log2, size, margin: 1.5 };
                let mut deep = Vec::new();
                ls::deep_walk(&t, &bt, &view, &ls::WalkOptions { order: n + k, lod_px: 0.0, budget: u64::MAX }, ls::switch_px(&t), &mut |g| deep.push(*g));
                let inner = |g: &ls::Segment| g.a[0].abs() < 140.0 && g.a[1].abs() < 90.0;
                let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
                let want: Vec<&ls::Segment> = shallow.iter().filter(|g| inner(g)).collect();
                let matched = want.iter().filter(|g| deep.iter().any(|d| near(g.a, d.a) && near(g.b, d.b))).count();
                (matched, want.len(), deep.len())
            });
            let (pass, result) = match result {
                Some((m, w, d)) => (m == w && w > 100, format!("{m} of {w} segments in place to 1e-3 px ({d} drawn deep, {} shallow)", shallow.len())),
                None => (false, "the deep tables could not be built".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "L-system",
                name: "the Koch curve zoomed 3^100 about its end is itself".into(),
                params: format!("order 6 at 300×200 vs order 106 at 5e47×, {p}-bit tables"),
                result,
                threshold: "every inner segment matched to 1e-3 px",
                pass,
            });
        }
        for o in fractadyne_gpu::lsystem::check::coverage(device, queue) {
            let (pass, result) = match o.result {
                Ok(s) => (true, s),
                Err(e) => (false, e),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "L-system",
                name: o.name,
                params: o.params,
                result,
                threshold: "exact, edge texels aside",
                pass,
            });
        }
        // Image export draws the view offscreen in tiles: the tiles must make the one picture.
        let (pass, result) = match crate::lsystem_view::export::tiling_check(device, queue) {
            Ok(s) => (true, s),
            Err(e) => (false, e),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "L-system",
            name: "an image export is the same in tiles as whole".into(),
            params: "mango leaf, 333×221, 2× supersampled, 64-texel tiles vs one".into(),
            result,
            threshold: "edge pixels only, ≤ 0.5%",
            pass,
        });
        // A tour of an L-system: "Tour from current view" of a plant zoomed in, read back by the
        // tour reader — starting at the plant's framed home with its system, order and angle,
        // ending at the view — and the end's frame drawn as the tour renderer draws it.
        {
            use std::f64::consts::{LN_10, LN_2};
            let (fractal, viewport) = (self.fractal, self.viewport.clone());
            self.fractal = FractalKind::LSystem;
            if let Some(s) = library::find("Plant (ABOP 1.24a)").and_then(|e| e.system().ok()) {
                self.lsystem.set_system(s);
            }
            self.lsystem.set_angle(Some(30.0));
            self.lsystem.fixed_order = Some(5);
            self.viewport = fractadyne_core::Viewport::new(640.0, 360.0);
            let ([hx, hy], home_l10) = self.lsystem_home_view();
            // 16× in on the home view's center: past "deep", so the tour recenters, then dives.
            let want_log2 = home_l10 * std::f64::consts::LOG2_10 + 4.0;
            let bf = |v: f64| fractadyne_core::BigFloat::from_f64(v, 128);
            self.viewport.set_center_log2mag(bf(hx), bf(hy), want_log2);
            let text = self.build_dive_script("", 4.0);
            let (pass, result) = match crate::scripting::parse_tour_text(&text) {
                Err(e) => (false, format!("the tour does not parse: {e}")),
                Ok(pb) => {
                    let (a, b) = (pb.sample(0.0), pb.sample(pb.total));
                    let start = a.fractal == FractalKind::LSystem
                        && a.ls.system.as_deref() == Some(&self.lsystem.system)
                        && a.ls.order == Some(5)
                        && a.ls.angle == Some(30.0)
                        && (a.logmag / LN_10 - home_l10).abs() < 1e-6;
                    let end = (b.logmag / LN_2 - want_log2).abs() < 1e-6;
                    self.apply_tour_lsystem(&b.ls);
                    self.viewport = fractadyne_core::Viewport::new(320.0, 180.0);
                    self.viewport.set_center_log2mag(b.cx, b.cy, b.logmag / LN_2);
                    let bg = self.interior_color();
                    let lit = self.lsystem_tour_frame(device, queue, [320, 180]).map_or(0, |r| {
                        r.pixels.chunks(4).filter(|p| (0..3).any(|k| (p[k] - bg[k]).abs() > 1e-3)).count()
                    });
                    (
                        start && end && lit > 300,
                        format!("start at the plant's home with its system, order and angle {start}; ends at the view {end}; the end's frame drew {lit} pixels"),
                    )
                }
            };
            self.fractal = fractal;
            self.viewport = viewport;
            self.lsystem = crate::lsystem_view::LSystemState::default();
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "L-system",
                name: "a tour from an L-system view starts at its home and draws its end".into(),
                params: "ABOP 1.24a at 30°, order 5, 16× in: Tour from current view, read back".into(),
                result,
                threshold: "start, end, > 300 pixels drawn",
                pass,
            });
        }
    }
}
