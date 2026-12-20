# The scripts

One line per script: what it does, who runs it, and where it is referenced (checked by grep over
the tree on 2026-12-20). A script referenced nowhere but here is a candidate for the archive; none
is removed without the maintainer's word.

## Building and packaging

| Script | What it does | Run by | Referenced from |
| ------ | ------------ | ------ | --------------- |
| `build-accelerated.ps1` | Builds and packages the accelerated (MPFR) Windows build, installs it locally. | the maintainer after every merge | `release.yml`, README |
| `build-accelerated.sh` | The same for Linux x64. | the Linux test rig | `release.yml` |
| `make-delay-libs.sh` | Delay-import libraries for libmpfr/libgmp, for the accelerated Windows build. | `build-accelerated.ps1` | `build-accelerated.ps1` |
| `windows-build.ps1` | Pulls the latest source from GitHub and builds it on a fresh Windows machine. | testers | README |
| `linux-build.sh` | The same on Linux. | testers | README |
| `setup.ps1` | Installs the Windows build prerequisites (rustup, the VS build tools, NASM). | testers | README |
| `publish-share.ps1` | Assembles one version's packages, checksums them, copies them to the local share. | the maintainer | CHANGELOG, `build.rs`, the package-list unit test; `release.yml` repeats its file lists (SCR-04) |
| `make_windows_icon.py` | The window and exe icon from the app's own render. | the maintainer, on an icon change | `build.rs` |
| `subset_lucide.py` | The Lucide icon subset and its Rust constants (`icons.rs` is generated: edit this). | the maintainer, on an icon change | `icons.rs` |
| `subset_math_font.py` | The formula editor's math font subset. | the maintainer | `ui/textbook` |
| `subset_names_font.py` | The tiny fonts that draw each language's own name. | the maintainer | `theme.rs`, the icons coverage test |

## Release gates and validation

| Script | What it does | Run by | Referenced from |
| ------ | ------------ | ------ | --------------- |
| `run_ledger.py` | Runs one release gate and records its exit code against the binary that ran it. | the release checklist | `release_checklist.py` |
| `gate_selfcheck.py` | The meta-gate: every gate must go red when what it guards breaks. | the release checklist | `tunables.rs` (the instruments it drives), design/live-render-robustness.md |
| `checklist_coverage.py` | Resolves every manual-checklist step's enforcer against the tree. | CI, the release checklist | `ci.yml` |
| `release_checklist.py` | Generates the manual pre-release checklist workbook. | the maintainer | CONTRIBUTING.md |
| `gpu-validate.ps1` / `gpu-validate.sh` | The whole hardware-validation battery on one machine, as one bundle to send back. | testers, the field agent | DIAGNOSTICS.md |
| `radeon-verify.ps1` | Verifies the 2026-08-15 device-loss fix on the machine that showed it. | the maintainer, on that machine | design/live-render-robustness.md, TODO |
| `dev-bench-suite.ps1` | The performance and self-check battery a machine runs before a build is published. | the maintainer | this file only (candidate) |
| `frametest.ps1` | The interframe-stutter test on a stepped deep-zoom dive. | the maintainer | ARCHITECTURE.md, CHANGELOG; the autodive and logcheck harnesses name it |
| `profile.ps1` | Builds the optimized binary and runs the profiling harness. | the maintainer | CHANGELOG (candidate) |
| `profile-bla.ps1` | Profiles with BLA off and on. | the maintainer | CHANGELOG (candidate) |
| `profile-compare.ps1` | Compares two profile logs. | the maintainer | `profile.ps1` |
| `resize-smoke.ps1` | A real-window resize smoke test (moves the mouse; local only). | the maintainer | TODO only (candidate) |
| `coverage.ps1` | Measures test coverage locally. | the maintainer | CONTRIBUTING.md |
| `truth_check.py` | Grades a renderer's raw iteration counts against a reference-grade truth. | the maintainer | `pi_points.py`, `tip_ladder.py`, the optics self-test, bench-kit |
| `farm_compare.py` | Compares a render-farm output with the same tour rendered on one machine. | the maintainer | design/remote-rendering |
| `zoomtest_report.py` | Analyzes `--zoomtest` logs. | the maintainer | DIAGNOSTICS.md |
| `framelog.py` | Reads the per-frame record. | the maintainer | design/live-render-robustness.md |
| `coloring_method_tour.py` | The live method tour, once per coloring method. | the maintainer | design/coloring-plan.md |
| `render-deepest.ps1` / `render-spiral-dive.ps1` | Render the deepest shipped location / the spiral dive, for the site and the release notes. | the maintainer | CHANGELOG |
| `test_names.py` | The full list of test names, dumped and compared across a refactor. | the maintainer | design/test-code-separation.md, `checklist_coverage.py` |
| `on_monitor.py` | Starts a command so its first window opens on a chosen monitor (Windows). | every harness launcher | `run_ledger.py` |

## Test machines (the field)

| Script | What it does | Run by | Referenced from |
| ------ | ------------ | ------ | --------------- |
| `field-agent.ps1` | Runs test jobs on a test machine, on request, through the share. | the field agent service | DIAGNOSTICS.md |
| `field-agent-setup.ps1` | Installs, pauses, resumes or removes the field agent on a test machine. | the maintainer, on the test machine | `field-add-machine.ps1` |
| `field-add-machine.ps1` | Makes a computer a test machine (runs `field-agent-setup.ps1` beside it). | the maintainer, on the new machine | this file (it expects to run from the share's `field\setup`, which `publish-share.ps1` does not fill: a maintainer step) |
| `field-request.ps1` | Asks the field agent on a test machine for a run and waits for it. | the maintainer | DIAGNOSTICS.md |
| `farm-pluto.ps1` | Runs the render farm across this machine and a test machine through the field agent. | the maintainer | design/remote-rendering |
| `farm-linux.sh` | Builds on a Linux test machine from a git bundle. | the maintainer | design/remote-rendering |
| `linux-report.sh` | Gathers a diagnostics bundle on the Linux test rig. | the Linux test rig | CHANGELOG; `pull-linux-reports.ps1` fetches what it makes |
| `pull-linux-reports.ps1` | Pulls those bundles to the Windows dev box. | the maintainer | `linux-report.sh`, TODO |

## Source and text checks

| Script | What it does | Run by | Referenced from |
| ------ | ------------ | ------ | --------------- |
| `check_text_hygiene.py` | Fails on encoding, escaping and line-ending damage. | CI, before every commit | `ci.yml`, CONTRIBUTING.md |
| `check_test_layout.py` | Fails when test code sits among the functional sources. | CI | `ci.yml` |
| `check_ui_text.py` | Fails when interface text is written in the code instead of the language files. | the maintainer | design/multilingual (candidate for CI) |
| `check_i18n.py` | Checks the language files against the English one. | the maintainer | design/multilingual |
| `check_move_only.py` | Proves a commit only moved code. | the maintainer, on a split | design/test-code-separation.md |
| `i18n_to_csv.py` / `i18n_from_csv.py` | Every message of every language as one table, and back. | the maintainer, for a native review | CHANGELOG (the translation review) |
| `todo_index.py` | Regenerates the open-items index at the top of TODO.md. | the maintainer | TODO.md |

## Research

| Script | What it does | Run by | Referenced from |
| ------ | ------------ | ------ | --------------- |
| `lanes.py` | Loads a `--render-lanes` folder into NumPy and colors it. | the maintainer | design/coloring-plan.md |
| `minibrot_offsets.py`, `pi_points.py`, `tip_ladder.py` | Validation point sets: minibrot offsets, the pi points, the antenna tip at every depth. | the maintainer | bench-kit, the truth harnesses, each other |
| `dive-capture/` | Captures a dive as frames (its own README). | the maintainer | `dive-capture/README.md` |
