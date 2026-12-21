#!/usr/bin/env python3
"""Resolve every manual-checklist step's declared enforcer against the actual tree.

    python scripts/checklist_coverage.py            # report + fail on a broken claim
    python scripts/checklist_coverage.py --cargo    # also resolve test names via `cargo test --list`
    python scripts/checklist_coverage.py --release 0.3.0-beta.20   # + every run: row was run

A row that CLAIMS an automated enforcer it no longer has is worse than a row claiming none: the
reviewer skims it, and nothing is checking. So every non-`planned:` enforcer must resolve to
something that exists, and this exits non-zero when one does not.

`planned:` entries are counted as OUTSTANDING, never as covered. They are a work list, not
coverage, and the summary keeps the two apart on purpose.

`run:<command>` entries are RUN-GATED: the command must exist (a flag in the argument parser, or a
script in the tree), and with `--release VERSION` it must also have been RUN for that release —
a row in `validation/runs/VERSION.tsv` (`scripts/run_ledger.py`) from that version's binary, from a
committed tree, with exit 0. A harness that exists is not a gate that ran.

See design/checklist-automation.md for what each row is meant to enforce.
"""
import argparse
import importlib.util
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def load_script(name):
    p = os.path.join(ROOT, "scripts", name + ".py")
    spec = importlib.util.spec_from_file_location(name, p)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def load_checklist():
    return load_script("release_checklist")  # its own asserts check STEPS/ENFORCERS alignment


def run_target_exists(cmd, argparse_src):
    """A `run:` command names something real: its first `--flag` is in the argument parser, or its
    first path-like token is a file in the tree. (An `[exit …]` suffix is not part of it.)"""
    for tok in cmd.split("[exit ")[0].split():
        if tok.startswith("--"):
            return ('"%s"' % tok) in argparse_src
        if "/" in tok or tok.endswith((".py", ".ps1", ".sh")):
            return os.path.exists(os.path.join(ROOT, tok.replace("/", os.sep)))
    return False


def read(rel):
    p = os.path.join(ROOT, rel.replace("/", os.sep))
    if not os.path.exists(p):
        return None
    with open(p, encoding="utf-8", errors="replace") as f:
        return f.read()


def rust_sources():
    """Every .rs file in the workspace crates, concatenated once."""
    out = []
    for base, _dirs, files in os.walk(os.path.join(ROOT, "crates")):
        if "target" in base.split(os.sep):
            continue
        for fn in files:
            if fn.endswith(".rs"):
                with open(os.path.join(base, fn), encoding="utf-8", errors="replace") as f:
                    out.append(f.read())
    return "\n".join(out)


def cargo_test_names():
    """Authoritative test list. Needs the test binaries built; falls back to None."""
    try:
        r = subprocess.run(
            ["cargo", "test", "--workspace", "--release", "--", "--list"],
            cwd=ROOT, capture_output=True, text=True, timeout=1800,
        )
    except Exception:
        return None
    if r.returncode != 0:
        return None
    return {m.group(1) for m in re.finditer(r"^(\S+): test$", r.stdout, re.M)}


def stale_doc_headings(m):
    """Area headings in the plan document whose step range no longer matches the checklist.

    ⛔**This drifted silently for NINE of seventeen areas before anyone noticed** (2026-09-05):
    steps were appended to Locations, Tools, Help & settings and the rest without widening the
    `### Area (a–b)` heading above them, and a whole `Linux` area appeared with no heading at all.
    The per-row numbers stayed right — they are keyed to real step numbers — so the damage was
    invisible from inside the document: every heading looked plausible and told the reader to look
    at the wrong steps.

    A document that says which step it is explaining is worthless if the number is wrong, and
    nothing checked it. Now something does. Returns `(area, what the doc says, what it is)`.
    """
    doc = read("design/checklist-automation.md")
    if doc is None:
        return []
    real = {}
    for i, (area, _a, _e) in enumerate(m.STEPS, start=1):
        lo, hi = real.get(area, (i, i))
        real[area] = (min(lo, i), max(hi, i))
    out = []
    for mo in re.finditer(r"^### (.+?) \((\d+)(?:[–-](\d+))?\)\s*$", doc, re.M):
        area = mo.group(1)
        if area not in real:
            continue  # a section about something other than a checklist area
        lo = int(mo.group(2))
        hi = int(mo.group(3)) if mo.group(3) else lo
        if (lo, hi) != real[area]:
            shown = "%d" % lo if lo == hi else "%d-%d" % (lo, hi)
            r = real[area]
            out.append((area, shown, "%d" % r[0] if r[0] == r[1] else "%d-%d" % r))
            continue
        # ⭐The heading being right is not enough: the ROWS under it carry step numbers too, and
        # theirs were stale by up to 17 while every heading still looked plausible. A section's
        # rows run contiguously from its first step, so the first row must BE that step and no row
        # may run past the area's end. Trailing steps with no row at all are a documentation gap,
        # counted separately by `undocumented_steps` - not silent, but not a failure either.
        rows = doc_rows(doc, mo.end())
        if not rows:
            continue
        if rows[0][0] != lo:
            out.append((area + " (first row)", "%d" % rows[0][0], "%d" % lo))
        elif rows[-1][1] > hi:
            out.append((area + " (last row)", "%d" % rows[-1][1], "<= %d" % hi))
        else:
            for (_a1, b1), (a2, _b2) in zip(rows, rows[1:]):
                if a2 != b1 + 1:
                    out.append((area + " (row gap)", "%d then %d" % (b1, a2), "consecutive"))
                    break
    return out


def doc_rows(doc, start):
    """`(from, to)` of each `| N |` / `| N–M |` table row in the section beginning at `start`."""
    end = len(doc)
    for nxt in re.finditer(r"^#{2,3} ", doc[start:], re.M):
        end = start + nxt.start()
        break
    rows = []
    # ` +\|`: the tables are aligned in the source (user rule), so the number cell is padded.
    for mo in re.finditer(r"^\| (\d+)(?:[–-](\d+))? +\|", doc[start:end], re.M):
        a = int(mo.group(1))
        rows.append((a, int(mo.group(2)) if mo.group(2) else a))
    return rows


def undocumented_steps(m):
    """Steps inside an area whose plan section has no row for them. A visible gap, not a break."""
    doc = read("design/checklist-automation.md")
    if doc is None:
        return 0
    real = {}
    for i, (area, _a, _e) in enumerate(m.STEPS, start=1):
        lo, hi = real.get(area, (i, i))
        real[area] = (min(lo, i), max(hi, i))
    seen = 0
    for mo in re.finditer(r"^### (.+?) \((\d+)(?:[–-](\d+))?\)\s*$", doc, re.M):
        if mo.group(1) not in real:
            continue
        rows = doc_rows(doc, mo.end())
        seen += sum(b - a + 1 for a, b in rows)
    return len(m.STEPS) - seen


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--cargo", action="store_true",
                    help="resolve test names with `cargo test -- --list` instead of a source scan")
    ap.add_argument("--release", metavar="VERSION",
                    help="also require every run: row to have a recorded exit 0 from VERSION's binary")
    args = ap.parse_args()

    m = load_checklist()
    rs = rust_sources()
    def source(rel):
        text = read(rel)
        if text is None:
            sys.exit(f"checklist_coverage: {rel} is missing - a moved source file must be followed here")
        return text

    # The self-test's checks live in selftest.rs and, since the 0.4.0 work, in its own modules
    # (harness/selftest/*.rs: the orbit shape, the basins, the turned view...): a name in one of those
    # read as a broken claim while the check ran in every full self-test.
    selftest_dir = os.path.join(ROOT, "crates", "fractadyne-app", "src", "harness", "selftest")
    selftest = source("crates/fractadyne-app/src/harness/selftest.rs") + "".join(
        source(os.path.relpath(os.path.join(selftest_dir, fn), ROOT).replace(os.sep, "/"))
        for fn in sorted(os.listdir(selftest_dir))
        if fn.endswith(".rs")
    )
    # The walk's steps are in uitest.rs and, since hygiene stage 7f, the screens' setup in its own
    # modules (harness/uitest/open_<family>.rs).
    uitest_dir = os.path.join(ROOT, "crates", "fractadyne-app", "src", "harness", "uitest")
    uitest = source("crates/fractadyne-app/src/harness/uitest.rs") + "".join(
        source(os.path.relpath(os.path.join(uitest_dir, fn), ROOT).replace(os.sep, "/"))
        for fn in (sorted(os.listdir(uitest_dir)) if os.path.isdir(uitest_dir) else [])
        if fn.endswith(".rs")
    )
    # Flags are parsed in main.rs (windowed modes), cli.rs (headless), harness.rs and, since the
    # test-code separation (main 510c3796), the harness modes under src/harness/ (harness/modes.rs
    # parses --autodive-home and the other harness flags): without them step 32 read as a broken
    # claim on main.
    harness_dir = os.path.join(ROOT, "crates", "fractadyne-app", "src", "harness")
    harness_files = sorted(
        os.path.relpath(os.path.join(base, fn), ROOT).replace(os.sep, "/")
        for base, _dirs, files in os.walk(harness_dir)
        for fn in files
        if fn.endswith(".rs")
    )
    if not harness_files:
        sys.exit("checklist_coverage: crates/fractadyne-app/src/harness/ has no .rs file - a moved source tree must be followed here")
    # main.rs's argument parsing sits in the modules split out of it (hygiene stage 7d).
    main_split = (
        "startup.rs", "crash_guard.rs", "window_policy.rs", "session.rs", "app_windows.rs",
        "perf_state.rs", "accum.rs", "worker_pump.rs", "coloring_state.rs", "gradient_tools.rs",
        "gradient_editor.rs", "palette_io.rs", "readouts.rs", "locations.rs", "minimap.rs",
        "export_job.rs", "libraries.rs", "report.rs", "navigation.rs", "nav_history.rs",
        "home_anim.rs", "feature_solve.rs", "central_input.rs", "share.rs", "app_state.rs",
        "construct.rs", "cli_render.rs", "frame_readings.rs", "perf_hud.rs", "frame_loop.rs",
    )
    argparse_src = "".join(source(f"crates/fractadyne-app/src/{f}") for f in ("main.rs", "cli.rs", "harness.rs") + main_split) + "".join(
        source(f) for f in harness_files
    )
    listed = cargo_test_names() if args.cargo else None
    if args.cargo and listed is None:
        print("warning: `cargo test -- --list` did not run; falling back to a source scan")

    def resolve(e):
        """(ok, kind, detail). `ok` is None for rows that cannot have an enforcer."""
        if e in ("manual", "process"):
            return None, e, "no machine enforcer is possible"
        if e.startswith("planned:"):
            return None, "planned", e[len("planned:"):]
        if e.startswith("partial:"):
            ok, kind, detail = resolve(e[len("partial:"):])
            return ok, "partial/" + kind, detail
        kind, _, name = e.partition(":")
        if kind == "test":
            if listed is not None:
                hit = any(name in t for t in listed)
            else:
                hit = re.search(r"\bfn\s+%s\s*\(" % re.escape(name), rs) is not None
            return hit, "test", name
        # Anchor on the OPENING quote only: a check name is often the start of a format!
        # literal ("control changes the image \u2014 {name}"), so requiring the closing quote
        # would reject names that are genuinely there.
        if kind == "selftest":
            return ('"' + name) in selftest, "selftest", name
        if kind == "uitest":
            return ('"' + name) in uitest, "uitest", name
        if kind == "harness":
            return ('"%s"' % name) in argparse_src, "harness", name
        if kind == "script":
            return os.path.exists(os.path.join(ROOT, name.replace("/", os.sep))), "script", name
        if kind == "run":
            return run_target_exists(name, argparse_src), "run", name
        return False, "unknown", e

    covered, partial, planned, none_possible, broken, gated = [], [], [], [], [], []
    for i, ((_area, enf), step) in enumerate(zip(m.ENFORCERS, m.STEPS), start=1):
        ok, kind, detail = resolve(enf)
        row = (i, step[0], enf, detail)
        if ok is None:
            (planned if kind == "planned" else none_possible).append(row)
        elif not ok:
            broken.append((i, step[0], enf, "%s %r not found" % (kind, detail)))
        elif kind.endswith("run"):
            gated.append(row)
        elif kind.startswith("partial"):
            partial.append(row)
        else:
            covered.append(row)

    total = len(m.STEPS)
    print("Manual checklist: %d steps" % total)
    print("  %3d fully enforced      (a machine check fails if the behavior breaks)" % len(covered))
    print("  %3d partly enforced     (effect checked; gesture or judgment is not)" % len(partial))
    print("  %3d run-gated           (a recorded exit 0 from the release's binary; see --release)"
          % len(gated))
    print("  %3d outstanding         (declared in the plan, not yet implemented)" % len(planned))
    print("  %3d cannot be automated (needs a person, a second machine, or a second display)"
          % len(none_possible))
    gap = undocumented_steps(m)
    if gap:
        print("  %3d with no row in design/checklist-automation.md (documentation gap)" % gap)
    stale = stale_doc_headings(m)

    if broken:
        print("\n%d BROKEN CLAIM(S) - a row promises coverage that does not exist:" % len(broken))
        for i, area, enf, why in broken:
            print("  step %-3d %-18s %-52s %s" % (i, area, enf, why))
        return 1
    if stale:
        print("\n%d STALE HEADING(S) in design/checklist-automation.md - its step numbers no"
              % len(stale))
        print("longer describe the steps they name:")
        for area, doc_range, real in stale:
            print("  %-20s doc says %-10s checklist is %s" % (area, doc_range, real))
        return 1
    # The goldens' exact comparison holds only on the card that blessed them, so that card IS the
    # release gate's reference (release_checklist.REFERENCE_ADAPTER).
    blessed = (read("validation/golden/BLESSED-GPU.txt") or "").strip()
    if blessed != m.REFERENCE_ADAPTER:
        print("\nThe goldens were blessed on %r, not the declared reference adapter %r"
              % (blessed or "(no BLESSED-GPU.txt)", m.REFERENCE_ADAPTER))
        print("(validation/golden/BLESSED-GPU.txt vs REFERENCE_ADAPTER in scripts/release_checklist.py).")
        print("Re-bless on the reference card, or change both on purpose.")
        return 1
    print("  goldens blessed on the reference adapter (%s)" % blessed)
    if planned:
        print("\nOutstanding, in step order:")
        for i, area, _enf, detail in planned:
            print("  step %-3d %-18s %s" % (i, area, detail))
    if args.release:
        return check_release(args.release, gated)
    if gated:
        print("\nRun-gated (`--release VERSION` checks each was run, exit 0, from that build):")
        for i, area, _enf, detail in gated:
            print("  step %-3d %-18s %s" % (i, area, detail))
    return 0


def check_release(version, gated):
    """Every `run:` row has a recorded exit 0 from `version`'s binary, built from a committed tree."""
    ledger = load_script("run_ledger")
    rows = ledger.read_ledger(version)
    missing = []
    print("\nRun-gated rows for %s (validation/runs/%s.tsv, %d recorded run(s)):" % (version, version, len(rows)))
    for i, area, _enf, needle in gated:
        verdicts = [ledger.satisfies(r, version, needle) for r in rows]
        good = [why for ok, why in verdicts if ok]
        if good:
            print("  ok      step %-3d %-18s %s  [%s]" % (i, area, needle, good[-1]))
            continue
        # The closest evidence, so a failed or dirty run is not reported as "never run".
        near = [why for ok, why in verdicts if not ok and why != "not this gate"]
        print("  NOT RUN step %-3d %-18s %s  [%s]" % (i, area, needle, near[-1] if near else "no run recorded"))
        missing.append(i)
    if missing:
        print("\n%d run-gated row(s) have no exit-0 run from %s's binary. Record one with" % (len(missing), version))
        print("  python scripts/run_ledger.py run -- <the command>")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
