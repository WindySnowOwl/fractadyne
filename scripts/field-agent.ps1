# field-agent.ps1 - run Fractadyne test jobs on a test machine, on request, through the share.
#
# Installed and started by field-agent-setup.ps1 (run THAT, not this). It runs in the logged-on
# user's own desktop session, hidden, and every 30 s looks in <share>\field\requests\ for a job.
#
# WHY SHARE POLLING: the test machine accepts no inbound connection of any kind. It only reads and
# writes the share it already uses for builds, and the dev box asks for a run by dropping a small
# JSON file there (scripts/field-request.ps1). The results come back the same way.
#
# WHAT IT WILL RUN - and nothing else:
#   battery   gpu-validate.ps1 from a PUBLISHED package
#   harness   fractadyne.exe from a PUBLISHED package, with flags from a fixed allow-list
#             (see $Allowed below); optionally several builds, interleaved A,B,A,B for an A/B;
#             optionally at a given VIEW (staged as the run's session - see New-ViewSession)
#   events    read-only: the Windows event log's display-driver resets and crash reports
#   farm-client  fractadyne.exe from a PUBLISHED package as ONE render client of a farm controller
#             (v14, design/remote-rendering.md): it dials out to the controller the request names
#             (this machine opens no port), renders one job, and exits; the request's farm key is
#             written to the run's local folder and redacted from the results
# A "published package" is a zip in <share>\builds\<tag>\ whose sha256 matches that folder's
# BUILD-ID.txt. It is copied to this machine, checked, extracted under %LOCALAPPDATA%, and run from
# there - never straight off the share. Anything else in a request is refused, with the reason.
#
# WHEN IT RUNS - only when the machine is free:
#   * the workstation is unlocked (a locked session's windows are not on screen, so their timings
#     would not be a user's), and
#   * nobody has touched the keyboard or mouse for IdleMinutes (default 5; setup -IdleMinutes), and
#   * Fractadyne is not already open (it would share the GPU with the test, and it is yours), and
#   * nothing is paused: <share>\field\PAUSE, or %LOCALAPPDATA%\Fractadyne-field\PAUSE.
# Otherwise the job waits, and the heartbeat (<share>\field\agent\<COMPUTER>.json) says why. While a
# job runs the display is kept awake, and the result records whether anyone used the machine
# during it (that would make its timings suspect).
#
# It never kills a process it did not start. A job that overruns its timeout has ITS process tree
# stopped, by process id.
#
# UPDATES itself (v3+): a higher $AgentVersion in <share>\field\setup\field-agent.ps1 is copied over
# this file between jobs, and the scheduled task restarts it (see Test-SelfUpdate).
#
# ASCII-only on purpose: Windows PowerShell 5.1 reads a BOM-less .ps1 as ANSI.

[CmdletBinding()]
param(
    # Poll once and exit (for testing by hand).
    [switch]$Once,
    # Testing only: skip the idle and lock checks. Never set by the scheduled task.
    [switch]$IgnoreIdle,
    # Override the installed config (share root, idle minutes).
    [string]$Share = "",
    [int]$IdleMinutes = -1
)

$ErrorActionPreference = "Continue"
$AgentVersion = 44   # 44: --mass (up to four, each X,Y,PULL[,SWIRL[,SOFT]]) and --mass-falloff 1|2 for the modes that render, and --render-iter (the iteration data, fractadyne_iter.exr in the run's folder, delivered up to 1 GB): the masses' deep exports on another card, scored against the arbitrary-precision truth here (design/masses.md, 2026-12-11). 43: --equipotential-rays (it takes no value; no other line option), for the modes that render: a picture of the rays of coloring plan D1, which a self-test says the RX 6800 XT draws wrong (2026-11-30). 42: a battery may pin a graphics card ("adapter", a word as the harness's --adapter takes), for a build whose gpu-validate.ps1 has -Adapter (refused otherwise): on a machine with two cards each card's goldens come from a battery on it (PLUTO's default became its RTX 3070, 2026-11-26). 41: --coloring-matrix with --quick, --only and --views (a package TOML): every coloring method across the families and depth bands, its contact sheets, coloring-matrix.json and summary.md in a folder the agent names and delivers (up to 1 GB): the coloring plan's B1 on another card (2026-11-11). 40: coloring and view flags for the modes that render (--method, --trap, --stripe-freq, --stripe-tail, --palette, --binary, --cycle, --offset, --iter-div, --normalize, --log-palette, --light, --light-angle, --light-height, --de, --glow-strength, --glow-width, --fractal with _ for a space, --julia, --julia-c) and --profile with --reps and --regions (a package TOML or field\locations\NAME.toml; its JSON comes back with the logs): the coloring plan's A7, every method, family and depth on another card (2026-11-11). 39:--uitest (the UI walk; the agent names its folder and delivers the bundle, up to 1 GB) with the FRACTADYNE_UITEST_ONLY instrument (which steps, by name), --export-live for --shot (the Export dialog's own route while the live view draws; the agent names the file and delivers it), and --benchmark-std with --res, --depth, --burnin and --ultra (the standardized benchmark, comparable across machines; its report comes back): whether a custom formula's background compile and a live export survive OpenGL's one-second context lock on Eris, and the machines' benchmark (2026-11-10). 38: carry_config (each run after the first starts with the previous run's config folder, its logs left behind: what one launch saved, the next reads, such as the start-up speed check's speed-checks.toml, 2026-11-10). 37: no Windows crash dialog for the runs (SetErrorMode, inherited): on Windows 10 a crashed run waited on "has stopped working" until someone closed it (Venus, 2026-11-10). 36: --gl-link-bisect and --gl-link-minutes (what in the renderer's shader an OpenGL driver's compiler crashes on, each variant linked by a child process of its own; Eris, 2026-11-09). 35: the RUST_LOG instrument (TARGET=LEVEL pairs, checked; observes only: which shader wgpu's OpenGL backend was compiling when Eris's driver died, 2026-11-09), and a status file's rename is retried while a reader on the share holds it open (a finished request stayed "running"). 34: a request names the machine it is for ("machine", a COMPUTERNAME), so two test machines can poll one share and each takes only its own (a request without one, filed before v34, is any agent's); action app-logs (this machine's own Fractadyne log folder - the sessions its user ran, not the agent's - for the last DAYS days: why the app died on a machine whose user is elsewhere, Eris 2026-11-08); app-logs and events run while the machine is in use (they read files and the event log and open no window); WGPU_BACKEND (vulkan, gl or dx12) as an instrument. 33: --divetest (a tour shipped in the package; the agent names --out and delivers divetest.json), the FRACTADYNE_DIVETEST_GLIDE and FRACTADYNE_NO_PREFETCH instruments (the interactive glide and its no-lookahead baseline), and sample_threads (the run's threads sampled 4 times a second while it runs, into threads.csv: how many are on a core and how many wait for one; observes only) - TODO PR-A5, CPU oversubscription on this machine's 8 threads (2026-11-07). 32: FRACTADYNE_ZOOMTEST_HOME_SHOTS (seconds between window captures of a --zoomtest-home run's Home; observes only), and a --zoomtest run's window captures (home-shot-*.png, click-shot-*.png, up to 1 GB) come back in shots/: what a stepped Home puts on the screen (2026-10-26). 31: a request's view center (center_re/center_im) may be up to 5000 characters, as v22 allows in arguments (it was 400: a view past ~1e400x, such as the 2^1663 Home glide, was refused as "not plain decimals"). 30: --zoomtest-home [REST_S] and --zoomtest-quiet S (the toolbar Home glide after the start view rests: the zoom-out from extreme depth, 2026-10-26). 29: --live-panel (the live-render front panel at a size, off|strip|panel|full: its cost on this card) and --zoomtest-gate (the zoom harness's own verdict, smooth|appetite). 28: a battery's regime step (W9) is read into the status detail. 27: --soak-location (a package view file: W9's regime rungs soak validation/field/*.fdn). 26: an accelerated battery takes the standard package's gpu-validate-expected.json and dive-capture too (it could not judge itself, and skipped the screen step). 25: --formula and --formula-params (a custom formula written without spaces, z=z^3+c; its parameters re,im;re,im). 24: record_decide (a harness request may ask its runs to record their lifted live decisions, FRACTADYNE_RECORD_DECIDE, into a file in each run's own folder; delivered as decide.jsonl, up to 2 GB; observes only, the path is the agent's, never the request's). 23: an explicitly named DEV build (vX.Y.Z-beta.N.dev.M, a test build published under its own tag) is accepted; "latest" still skips them. 22: coordinates up to 5000 characters (a 6.8e3999 view's center has 4031 digits). 21: a --render's image comes back (PNGs the run wrote in its folder, up to 1 GB each): a still split across this machine's cards with --gpus (design/multi-gpu.md Phase 2) is checked against each card alone. 20: frames delivered up to 4 GB (a 30 fps tour at 1280x720 is about 2 GB). 19: --render-tour (a tour shipped in the package; the agent names --out and delivers the frames up to 1 GB, the folder's farm state and the local client's logs), --gpus (design/multi-gpu.md Phase 1: a tour on every graphics card through a farm on this machine), --fps, --ss and -y. 18: --shot (a location, captured once its supersampling converges; the agent names --out and delivers shot.png), --list-adapters, --adapter and --worker-gpu (design/multi-gpu-live.md L2: a second GPU in the live view). 17: farm-client "adapters" (--adapters: all of this machine's GPUs, or some, each its own session) and a 24 h ceiling (a long tour render; was 4 h). 16: farm-client "discover": first run --discover from the package and return what answered this machine's broadcast (the farm's network discovery). 15: farm-client in share mode (request "share": the client writes its frames to this agent's share). 14: farm-client (one render-farm job as a client of a controller) and --farmtest. 13: the FRACTADYNE_TRACE instrument, one category by name (observes only; the live-refresh verdicts on AMD). 12: --no-bla (the step-bounded worst case: every mode-2 step a full floatexp step). 2: screens; "used during run" only with the idle wait on. 3: request "view"; self-update. 4: request "env" (instruments); --soak-depth session. 5: --zoomtest-location session, --zoomtest-taps, --zoomtest-hold, --window (W9 motion rung). 6: the battery's screen step in the status. 7: the FRACTADYNE_PASS_CLOCK instrument. 8: FRACTADYNE_SEED_BUDGET. 9: recover jobs orphaned by a hang or reboot. 10: --tail-audit / --glitch-audit (headless, write no file; send with --render); coordinates up to 2000 characters (a 1e1105 view's center has 1141 digits). 11: plain --render as a mode (the [fd-perf] step counters; the image stays in the local run folder)
$PollSeconds = 30
$Home_ = Split-Path -Parent $MyInvocation.MyCommand.Path
$Cache = Join-Path $Home_ "cache"
$Work = Join-Path $Home_ "work"
$LocalLog = Join-Path $Home_ "agent.log"

# --- config -------------------------------------------------------------------------------------
$cfgPath = Join-Path $Home_ "config.json"
$cfg = $null
if (Test-Path $cfgPath) { $cfg = Get-Content $cfgPath -Raw | ConvertFrom-Json }
if (-not $Share) { $Share = if ($cfg -and $cfg.share) { [string]$cfg.share } else { [string]$env:FRACTADYNE_SHARE } }
if (-not $Share) { Write-Host "no share configured: run field-agent-setup.ps1, or pass -Share"; exit 1 }
if ($IdleMinutes -lt 0) { $IdleMinutes = if ($cfg -and ($cfg.PSObject.Properties.Name -contains "idle_minutes")) { [int]$cfg.idle_minutes } else { 5 } }
$Field = Join-Path $Share "field"
$ReqDir = Join-Path $Field "requests"
$ResDir = Join-Path $Field "results"
$AgentDir = Join-Path $Field "agent"
$Computer = $env:COMPUTERNAME
# Every run gets its own config dir, and its logs must land there to be collected.
Remove-Item Env:FRACTADYNE_LOG_DIR -ErrorAction SilentlyContinue
# A decision recording is armed per run, by the agent, only when a request asks (v24).
Remove-Item Env:FRACTADYNE_RECORD_DECIDE -ErrorAction SilentlyContinue

# --- one agent per user session ---------------------------------------------------------------
$mutex = New-Object System.Threading.Mutex($false, "Local\FractadyneFieldAgent")
if (-not $mutex.WaitOne(0)) { Write-Host "another field agent is already running in this session"; exit 0 }

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class FdField {
    [StructLayout(LayoutKind.Sequential)]
    struct LASTINPUTINFO { public uint cbSize; public uint dwTime; }
    [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LASTINPUTINFO plii);
    [DllImport("kernel32.dll")] static extern uint SetThreadExecutionState(uint esFlags);
    public static double IdleSeconds() {
        LASTINPUTINFO l = new LASTINPUTINFO();
        l.cbSize = (uint)Marshal.SizeOf(l);
        if (!GetLastInputInfo(ref l)) return -1;
        return unchecked((uint)Environment.TickCount - l.dwTime) / 1000.0;
    }
    [DllImport("kernel32.dll")] static extern uint SetErrorMode(uint uMode);
    // SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX, for this process and
    // (inherited) every process it starts: a crash ends the run instead of waiting on a dialog.
    public static void NoCrashDialogs() { SetErrorMode(0x8003u); }
    // ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED, and back.
    public static void KeepAwake() { SetThreadExecutionState(0x80000003u); }
    public static void AllowSleep() { SetThreadExecutionState(0x80000000u); }
}
public class FieldRefused : Exception { public FieldRefused(string m) : base(m) {} }
"@
# v37: Windows 10 showed "fractadyne.exe has stopped working" for a test run that crashed (Venus,
# 2026-11-10), and the run waited on that dialog until someone closed it. A child process inherits
# this error mode, so a crash now ends its run; Fractadyne's own crash report is unaffected.
[FdField]::NoCrashDialogs()

# --- small helpers ------------------------------------------------------------------------------
$Utf8 = New-Object System.Text.UTF8Encoding($false)

function Write-Log([string]$msg) {
    try {
        if ((Test-Path $LocalLog) -and (Get-Item $LocalLog).Length -gt 1MB) { Move-Item $LocalLog "$LocalLog.1" -Force }
        Add-Content -Path $LocalLog -Value ("{0:yyyy-MM-dd HH:mm:ss} {1}" -f (Get-Date), $msg)
    }
    catch {}
}

# Write JSON without a BOM, via a temp file and a rename, so a reader never sees half a file.
# (v35) The rename is retried: it fails while a reader on the share has the file open, and one did
# at the wrong moment (Eris, 2026-11-09: a finished request's status.json stayed "running", the
# final status left beside it as status.json.tmp-6220).
function Write-JsonFile([string]$path, $obj) {
    $tmp = "$path.tmp-$PID"
    [IO.File]::WriteAllText($tmp, ($obj | ConvertTo-Json -Depth 8), $Utf8)
    for ($try = 1; ; $try++) {
        try { Move-Item -LiteralPath $tmp -Destination $path -Force -ErrorAction Stop; return }
        catch {
            # Given up, as before v35 (the agent runs with errors continuing): logged, not thrown.
            if ($try -ge 40) { Write-Log "could not replace $path after $try tries: $($_.Exception.Message)"; return }
            Start-Sleep -Milliseconds 250
        }
    }
}

function Get-UtcStamp { (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ") }

# A request this agent will not run (state "rejected"), as opposed to one that failed while running.
function Stop-Refused([string]$why) { throw (New-Object FieldRefused $why) }

# Start-Process joins its arguments with spaces and quotes nothing.
function Format-Arg([string]$a) { if ($a -match '\s') { return "`"$a`"" } return $a }

function Test-Locked { [bool](Get-Process -Name LogonUI -ErrorAction SilentlyContinue) }

# The screens this session has, as Windows reports them (logical pixels). Behind a KVM switch that
# does not emulate the monitor, switching away can leave the session with no real display - and a
# test then renders to a desktop no one sees, with timings that are not a user's.
function Get-Screens {
    try {
        Add-Type -AssemblyName System.Windows.Forms -ErrorAction Stop
        return @([System.Windows.Forms.Screen]::AllScreens | ForEach-Object {
                "{0} {1}x{2}{3}" -f $_.DeviceName, $_.Bounds.Width, $_.Bounds.Height, $(if ($_.Primary) { " primary" } else { "" }) })
    }
    catch { return @("unknown: $($_.Exception.Message)") }
}

# v34: a request names the machine it is for ("machine", the COMPUTERNAME), so two test machines
# can poll one share and each takes only its own. A request without a name (filed before v34) is any
# agent's, as before; so is one that does not parse - whoever claims it refuses it, with the reason.
function Test-ForThisMachine([string]$path) {
    try { $r = [IO.File]::ReadAllText($path) | ConvertFrom-Json } catch { return $true }
    if ($null -eq $r) { return $true }
    $m = [string](Get-Field $r "machine" "")
    return ((-not $m) -or ($m -ieq $Computer))
}

function Get-MyRequests {
    return @(Get-ChildItem -LiteralPath $ReqDir -Filter "*.json" -ErrorAction SilentlyContinue | Sort-Object Name |
        Where-Object { Test-ForThisMachine $_.FullName })
}

function Write-Heartbeat([string]$state, [string]$detail, [string]$current = "") {
    try {
        if (-not (Test-Path $AgentDir)) { New-Item -ItemType Directory -Force -Path $AgentDir | Out-Null }
        $pending = @(Get-MyRequests).Count
        Write-JsonFile (Join-Path $AgentDir "$Computer.json") ([ordered]@{
                computer      = $Computer
                agent_version = $AgentVersion
                pid           = $PID
                last_poll_utc = Get-UtcStamp
                poll_seconds  = $PollSeconds
                state         = $state
                detail        = $detail
                current       = $current
                pending       = $pending
                idle_seconds  = [math]::Round([FdField]::IdleSeconds())
                idle_required = $IdleMinutes * 60
                locked        = (Test-Locked)
                screens       = @(Get-Screens)
            })
    }
    catch { Write-Log "heartbeat failed: $_" }
}

# Stop a process and everything it started - only ever called on a process this agent started.
function Stop-Tree([int]$Id) {
    foreach ($k in @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$Id" -ErrorAction SilentlyContinue)) {
        Stop-Tree ([int]$k.ProcessId)
    }
    Stop-Process -Id $Id -Force -ErrorAction SilentlyContinue
}

# Start a process, wait up to $TimeoutMin, return @{ exit; seconds; timed_out }.
function Invoke-Bounded([string]$File, [string[]]$Arguments, [string]$Cwd, [string]$Out, [string]$Err, [int]$TimeoutMin, [switch]$Hidden, [string]$ThreadsCsv = "") {
    # v33: the system counter's first reading takes seconds; take it before the run starts.
    $q = $null
    if ($ThreadsCsv) { $q = try { $c = New-Object Diagnostics.PerformanceCounter("System", "Processor Queue Length"); $null = $c.NextValue(); $c } catch { $null } }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $sp = @{ FilePath = $File; ArgumentList = $Arguments; WorkingDirectory = $Cwd; PassThru = $true
        RedirectStandardOutput = $Out; RedirectStandardError = $Err }
    # fractadyne.exe is a CONSOLE-subsystem program: it must share this (hidden) console, or it
    # opens a console window of its own on the tester's screen. Its render window is unaffected.
    if ($Hidden) { $sp.WindowStyle = "Hidden" } else { $sp.NoNewWindow = $true }
    $p = Start-Process @sp
    $null = $p.Handle   # so ExitCode is populated after a timed wait
    if ($ThreadsCsv) {
        # v33: sample the run while waiting for it: its threads on a core (Running) and waiting for
        # one (Ready), its CPU seconds, and the system's processor queue. Observes only.
        $limitMs = $TimeoutMin * 60 * 1000
        $rows = [Collections.Generic.List[string]]::new()
        $rows.Add("t,threads,running,ready,cpu_s,sys_queue")
        while (-not $p.WaitForExit(250)) {
            if ($sw.Elapsed.TotalMilliseconds -gt $limitMs) { break }
            try {
                $p.Refresh()
                $th = $p.Threads; $run = 0; $rdy = 0
                foreach ($t in $th) { if ($t.ThreadState -eq 'Running') { $run++ } elseif ($t.ThreadState -eq 'Ready') { $rdy++ } }
                $ql = if ($q) { $q.NextValue() } else { -1 }
                $rows.Add(("{0:F2},{1},{2},{3},{4:F2},{5}" -f $sw.Elapsed.TotalSeconds, $th.Count, $run, $rdy, $p.TotalProcessorTime.TotalSeconds, $ql))
            } catch { }
        }
        try { [IO.File]::WriteAllLines($ThreadsCsv, $rows) } catch { }
        $timedOut = -not $p.HasExited
    }
    else { $timedOut = -not $p.WaitForExit($TimeoutMin * 60 * 1000) }
    if ($timedOut) { Stop-Tree $p.Id; $p.WaitForExit(10000) | Out-Null }
    $sw.Stop()
    $code = if ($timedOut) { $null } else { $p.ExitCode }
    return @{ exit = $code; seconds = [math]::Round($sw.Elapsed.TotalSeconds, 1); timed_out = $timedOut }
}

# --- builds: resolve, fetch, verify, extract --------------------------------------------------------
function Get-BuildId([string]$tag) {
    $p = Join-Path (Join-Path (Join-Path $Share "builds") $tag) "BUILD-ID.txt"
    if (-not (Test-Path -LiteralPath $p)) { throw "no BUILD-ID.txt for $tag on the share" }
    $lines = Get-Content -LiteralPath $p
    $sha = @{}
    foreach ($l in $lines) { if ($l -match '^sha256: ([0-9a-f]{64})  (\S+)$') { $sha[$Matches[2]] = $Matches[1] } }
    $pub = ($lines | Where-Object { $_ -match '^published_utc: ' } | Select-Object -First 1) -replace '^published_utc: ', ''
    return @{ path = $p; sha = $sha; published = $pub }
}

function Resolve-Tag([string]$want) {
    if ($want -and $want -ne "latest") {
        if ($want -notmatch '^v[0-9]+\.[0-9]+\.[0-9]+(-beta\.[0-9]+(\.dev\.[0-9]+)?)?$') { Stop-Refused "bad build tag: $want" }
        return $want
    }
    $best = $null; $bestPub = ""
    foreach ($d in @(Get-ChildItem -LiteralPath (Join-Path $Share "builds") -Directory -ErrorAction SilentlyContinue)) {
        if ($d.Name -notmatch '^v[0-9]+\.[0-9]+\.[0-9]+(-beta\.[0-9]+)?$') { continue }
        try { $id = Get-BuildId $d.Name } catch { continue }
        if ($id.published -gt $bestPub) { $best = $d.Name; $bestPub = $id.published }
    }
    if (-not $best) { throw "no published build found under $Share\builds" }
    return $best
}

# Returns the extracted package's root folder (the one holding fractadyne.exe).
function Get-Package([string]$tag, [string]$package) {
    $zipName = if ($package -eq "accelerated") { "fractadyne-$tag-windows-x64-accelerated.zip" } else { "fractadyne-$tag-windows-x64.zip" }
    $dest = Join-Path (Join-Path $Cache $tag) $package
    $root = if ($package -eq "accelerated") { $dest } else { Join-Path $dest "fractadyne-$tag-windows-x64" }
    $marker = Join-Path $dest ".verified"
    $id = Get-BuildId $tag
    if (-not $id.sha.ContainsKey($zipName)) { throw "BUILD-ID.txt for $tag lists no $zipName" }
    if ((Test-Path $marker) -and ((Get-Content $marker -Raw).Trim() -eq $id.sha[$zipName]) -and (Test-Path (Join-Path $root "fractadyne.exe"))) {
        return $root
    }
    Write-Log "fetching $zipName"
    $src = Join-Path (Join-Path (Join-Path $Share "builds") $tag) $zipName
    New-Item -ItemType Directory -Force -Path (Join-Path $Cache $tag) | Out-Null
    $zip = Join-Path (Join-Path $Cache $tag) $zipName
    Copy-Item -LiteralPath $src -Destination $zip -Force -ErrorAction Stop
    $got = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower()
    if ($got -ne $id.sha[$zipName]) {
        Remove-Item -LiteralPath $zip -Force -ErrorAction SilentlyContinue
        throw "$zipName sha256 $got does not match BUILD-ID.txt ($($id.sha[$zipName]))"
    }
    if (Test-Path $dest) { Remove-Item -LiteralPath $dest -Recurse -Force }
    Expand-Archive -LiteralPath $zip -DestinationPath $dest -Force
    Remove-Item -LiteralPath $zip -Force
    if (-not (Test-Path (Join-Path $root "fractadyne.exe"))) { throw "$zipName has no fractadyne.exe where expected" }
    Set-Content -LiteralPath $marker -Value $id.sha[$zipName]
    # Keep the three newest builds.
    Get-ChildItem -LiteralPath $Cache -Directory | Sort-Object LastWriteTime -Descending | Select-Object -Skip 3 |
    ForEach-Object { Remove-Item -LiteralPath $_.FullName -Recurse -Force -ErrorAction SilentlyContinue }
    return $root
}

# --- the harness allow-list -------------------------------------------------------------------------
# flag -> the values it takes. "?x" = optional. Values never contain spaces or quotes, and a file is
# only ever one shipped inside the package.
$Modes = @("--recordtest", "--zoomtest", "--motiontest", "--gputest", "--selftest", "--bench-matrix", "--livetest", "--chunk-sweep", "--soak", "--tail-audit", "--glitch-audit", "--render", "--render-iter", "--farmtest", "--shot", "--list-adapters", "--render-tour", "--divetest", "--gl-link-bisect", "--uitest", "--benchmark-std", "--profile", "--coloring-matrix")
$Allowed = @{
    # The audits render a view (--center/--zoom-log2/--iter/--size) twice and check the pixels that
    # differ against the arbitrary-precision oracle; they print a verdict and write no file. Send them
    # WITH --render: that makes the run a `render` task, so it gets the task log lines, the exit-time
    # log check, and the orbit cache OFF, which a bare audit does not (--render plus an audit counts
    # as ONE mode). A plain --render (v11) renders the view and logs its `[fd-perf]` line - the step
    # counters and GPU time - and writes fractadyne_render.png into the run's LOCAL folder (the
    # working directory); the image is not copied to the share, only the output and the logs.
    "--tail-audit" = @("?int"); "--glitch-audit" = @("?int"); "--render" = @()
    # v44: --render-iter renders the view's iteration data (fractadyne_iter.exr, in the run's LOCAL
    # folder), which comes back up to 1 GB: a card's raw iterations, to score against the
    # arbitrary-precision truth on the dev box.
    "--render-iter" = @()
    "--recordtest" = @("?int"); "--zoomtest" = @("?num"); "--zoomtest-rate" = @("num"); "--zoomtest-start-log2" = @("num")
    "--zoomtest-location" = @("loc"); "--zoomtest-taps" = @("taps"); "--zoomtest-hold" = @("num"); "--zoomtest-home" = @("?num"); "--zoomtest-quiet" = @("num"); "--motiontest" = @(); "--gputest" = @(); "--selftest" = @()
    "--selftest-filter" = @("word"); "--bench-matrix" = @(); "--livetest" = @("pkgfile"); "--size" = @("size")
    "--chunk-sweep" = @("?int"); "--soak" = @("int"); "--soak-depth" = @("depth"); "--center" = @("num", "num")
    "--zoom" = @("num"); "--zoom-log2" = @("num"); "--iter" = @("int"); "--set" = @("assign"); "--window" = @("size")
    # v12: BLA off makes every mode-2 step a full step - the most work a render can ask of a pass.
    # For the step-bounded passes (beta.150) that is the case the per-pass bound exists for. It is
    # heavier than any default render, so send it only with a build whose passes are bounded.
    "--no-bla" = @()
    # v14: a whole render farm on this machine (a controller and three loopback clients, one
    # corrupting frames, one killed) against a single-machine reference. Writes to a temp folder;
    # its verdict is in the output.
    "--farmtest" = @()
    # v18: the GPUs. --list-adapters prints them and exits; --adapter picks the window's (a number
    # from that list, or a word of a name); --worker-gpu opens a SECOND device for the live view's
    # settle supersampling ("same" = a twin on the window's own adapter). --shot loads a location,
    # waits for its supersampling to converge and captures the window: the agent adds --out itself,
    # into the run's local folder, and delivers shot.png with the logs. The location is a package
    # file or locations/NAME.fdn in the share's field folder (the package ships no test views).
    "--shot" = @("shotloc"); "--shot-timeout" = @("int"); "--list-adapters" = @()
    # v36: --gl-link-bisect finds what in the renderer's shader an OpenGL driver's compiler crashes on
    # (Eris, 2026-11-09): each variant is linked by a child process of its own, so a driver crash takes
    # only that child down; the results go to gl-link-probe/ in the run's log folder, which comes back
    # with the logs. --gl-link-minutes bounds the search. Send it with -TimeoutMin above that bound.
    "--gl-link-bisect" = @(); "--gl-link-minutes" = @("int")
    "--adapter" = @("word"); "--worker-gpu" = @("word")
    # v19: a tour shipped in the package, rendered into the run's local folder (the agent adds --out;
    # the frames are delivered when they total 4 GB or less). --gpus all | N,N renders it on several
    # of this machine's graphics cards through a render farm on this machine (design/multi-gpu.md
    # Phase 1): the folder's farm state and the local client's logs come back too.
    "--render-tour" = @("pkgfile"); "--gpus" = @("gpus"); "--fps" = @("num"); "--ss" = @("int"); "-y" = @()
    # v25: a custom formula and its parameters p1..p5, for any mode that renders (--render, the
    # audits, --shot). The formula is written WITHOUT spaces ("z=z^3+c"; a comma outside
    # parentheses separates statements, "t=sqr(z),z=t+p1*z+c"): a request's flags arrive split on
    # whitespace, and Start-Process quotes nothing.
    "--formula" = @("formula"); "--formula-params" = @("fparams")
    # v27: W9's regime rungs soak a view file shipped in the package (validation/field/*.fdn), with
    # FRACTADYNE_REF_ESCAPE_AT armed through -Instrument.
    "--soak-location" = @("pkgfile")
    # v29: the live-render front panel (design/blinkenlights.md) open at a size, for its cost on this
    # card against the same run without it; and the zoom harness's own verdict line.
    "--live-panel" = @("panel"); "--zoomtest-gate" = @("?gate")
    # v33: the live-dive harness: a tour shipped in the package, played in real-time windows at
    # increasing depths (report only). The agent adds --out and delivers divetest.json.
    # FRACTADYNE_DIVETEST_GLIDE (an instrument) drives it as the interactive glide.
    "--divetest" = @("pkgfile")
    # v39: the UI walk (every screen, or the steps FRACTADYNE_UITEST_ONLY names), screenshotting
    # each: the agent adds its folder, in the run's local folder, and delivers the bundle (report.md,
    # report.json, log.txt, the screenshots; up to 1 GB). --export-live, only with --shot, writes the
    # view's export by the Export dialog's own route while the live view goes on drawing: the agent
    # adds the file, in the run's local folder, and delivers it. --benchmark-std is the standardized
    # benchmark (pinned settings, comparable across machines; --ultra = --depth ultra); its report
    # is in the output and comes back as fractadyne_benchmark.txt.
    "--uitest" = @(); "--export-live" = @()
    "--benchmark-std" = @(); "--res" = @("res"); "--depth" = @("benchdepth"); "--burnin" = @("int"); "--ultra" = @()
    # v40: coloring and the view's family, for the modes that render (--render, the audits): every
    # coloring method, family and depth on this card (the coloring plan's A7). The app refuses an
    # unknown method, trap, palette or family, so the agent checks only the shape. A family name
    # with a space is written with _ ("Burning_Ship", "Multibrot_3"): a request's flags arrive split
    # on whitespace; the agent turns _ back into a space and quotes it. The windowed harnesses read
    # the session's coloring, not these flags.
    "--method" = @("key"); "--trap" = @("key"); "--stripe-freq" = @("num"); "--stripe-tail" = @("int")
    "--palette" = @("word"); "--binary" = @(); "--cycle" = @("num"); "--offset" = @("num"); "--iter-div" = @("int")
    "--normalize" = @(); "--log-palette" = @(); "--light" = @(); "--light-angle" = @("num"); "--light-height" = @("num")
    "--de" = @(); "--glow-strength" = @("num"); "--glow-width" = @("num")
    # v43: the rays (coloring plan D1), at their default spacing, width, strength and color.
    "--equipotential-rays" = @()
    # v44: the masses (design/masses.md): each --mass X,Y,PULL[,SWIRL[,SOFT]] (repeat for up to
    # four; the app refuses a fifth and checks the numbers), --mass-falloff 1 or 2.
    "--mass" = @("mass"); "--mass-falloff" = @("falloff")
    "--fractal" = @("fractal"); "--julia" = @(); "--julia-c" = @("num", "num")
    # v40: the profiler: each region rendered --reps times, its stages timed by GPU timestamps. The
    # regions are its built-in set, or a TOML file shipped in the package or put in the share's
    # field\locations folder. Its JSON goes to the run folder's logs\, which comes back.
    "--profile" = @(); "--reps" = @("int"); "--regions" = @("regions")
    # v41: the coloring matrix (coloring plan B1): the package's view set or another TOML in the
    # package, --quick for its quick views, --only for the cells whose view/variant contains the
    # text. The agent adds --out (a folder in the run's local folder) and delivers it.
    "--coloring-matrix" = @(); "--quick" = @(); "--only" = @("cell"); "--views" = @("pkgfile")
}
$ValuePattern = @{
    "int" = '^[0-9]{1,9}$'; "num" = '^[-+0-9.eE]{1,5000}$'; "word" = '^[A-Za-z0-9_.-]{1,64}$'
    "depth" = '^(session|[-+0-9.eE]{1,20})$'
    "size" = '^[0-9]{2,5}x[0-9]{2,5}$'; "assign" = '^[A-Za-z0-9_]{1,64}=[-+0-9.eE]{1,32}$'
    "pkgfile" = '^(tours|validation|benchmarks)/[A-Za-z0-9_./-]{1,160}\.(toml|fdn|kfr)$'
    # a package file, or "session" (the view the request staged)
    "loc" = '^(session|(tours|validation|benchmarks)/[A-Za-z0-9_./-]{1,160}\.(toml|fdn|kfr))$'
    # a package file, or a view the dev box put in the share's field\locations folder
    "shotloc" = '^((tours|validation|benchmarks)/[A-Za-z0-9_./-]{1,160}\.(toml|fdn|kfr)|locations/[A-Za-z0-9_.-]{1,64}\.fdn)$'
    "taps" = '^[0-9]{1,3},[0-9.]{1,8},[0-9.]{1,8}$'
    # a coloring-matrix cell id, or part of one: view/variant
    "cell" = '^[a-z0-9./-]{1,96}$'
    "panel" = '^(off|strip|panel|full)$'; "gate" = '^(smooth|appetite)$'
    "gpus" = '^(all|[0-9]{1,2}(,[0-9]{1,2}){1,7})$'
    # the formula language's characters, minus spaces, quotes and backslashes
    "formula" = '^[A-Za-z0-9_.+*/^(),=|<>!&:-]{1,500}$'
    # re,im;re,im;... (up to five pairs)
    "fparams" = '^[-+0-9.eE,;]{1,200}$'
    "res" = '^(720p|1080p|4k|5k)$'; "benchdepth" = '^(standard|ultra)$'
    # a mass: three to five numbers, comma separated (X,Y,PULL[,SWIRL[,SOFT]])
    "mass" = '^[-+0-9.eE]{1,40}(,[-+0-9.eE]{1,40}){2,4}$'; "falloff" = '^[12]$'
    # a method or trap key (smooth, stripe, cross, ...)
    "key" = '^[a-z][a-z0-9-]{0,31}$'
    # a family name, _ for a space (Mandelbrot, Burning_Ship, Multibrot_3, L-system)
    "fractal" = '^[A-Za-z][A-Za-z0-9_-]{0,31}$'
    # a profiler regions file: a package TOML, or one the dev box put in the share's field\locations
    "regions" = '^((tours|validation|benchmarks)/[A-Za-z0-9_./-]{1,160}\.toml|locations/[A-Za-z0-9_.-]{1,64}\.toml)$'
}

# Validate and resolve a harness argument list. Package files become absolute paths.
function Resolve-HarnessArgs([string[]]$argv, [string]$pkgRoot) {
    # NOTE: PowerShell variable names ignore case - a local "$modes" here WOULD BE the script's
    # "$Modes" list (it was, and every harness request was refused).
    $out = @(); $modeCount = 0; $i = 0
    while ($i -lt $argv.Count) {
        $flag = $argv[$i]; $i++
        if (-not $Allowed.ContainsKey($flag)) { Stop-Refused "flag not allowed: $flag" }
        if ($Modes -contains $flag) { $modeCount++ }
        $out += $flag
        foreach ($kind in $Allowed[$flag]) {
            $opt = $kind.StartsWith("?"); $k = $kind.TrimStart("?")
            $v = if ($i -lt $argv.Count) { $argv[$i] } else { $null }
            $isFile = $k -eq "pkgfile" -or $k -eq "shotloc" -or $k -eq "regions" -or ($k -eq "loc" -and $v -ne "session")
            if ($null -eq $v -or $v -notmatch $ValuePattern[$k] -or ($isFile -and $v -match '\.\.')) {
                if ($opt) { continue }
                Stop-Refused "$flag needs a $k value, got '$v'"
            }
            $i++
            if ($isFile) {
                $base = if ($v.StartsWith("locations/")) { Join-Path $Share "field" } else { $pkgRoot }
                $abs = Join-Path $base ($v -replace '/', '\')
                if (-not (Test-Path -LiteralPath $abs)) { Stop-Refused "$v is not in the package (or the share's field\locations)" }
                $v = $abs
            }
            # v40: "Burning_Ship" -> "Burning Ship" (quoted when the run starts, by Format-Arg).
            if ($k -eq "fractal") { $v = $v -replace '_', ' ' }
            $out += $v
        }
    }
    # An audit is sent WITH --render (see $Allowed): the pair is one mode.
    if (($out -contains "--render") -and (($out -contains "--tail-audit") -or ($out -contains "--glitch-audit"))) { $modeCount-- }
    if ($modeCount -ne 1) { Stop-Refused "exactly one harness mode is required, one of: $($Modes -join ' ')" }
    if (($out -contains "--export-live") -and -not ($out -contains "--shot")) { Stop-Refused "--export-live is a --shot option" }
    return , $out
}

# --- the jobs ---------------------------------------------------------------------------------------
function Get-Field($r, [string]$name, $default) {
    if ($r.PSObject.Properties.Name -contains $name -and $null -ne $r.$name) { return $r.$name }
    return $default
}

function Invoke-Battery($r, [string]$dir, $status) {
    $tag = Resolve-Tag ([string](Get-Field $r "build" "latest"))
    $package = [string](Get-Field $r "package" "standard")
    $root = Get-Package $tag $package
    $script = Join-Path $root "scripts\gpu-validate.ps1"
    if ($package -eq "accelerated") {
        # The flat MPFR package ships no battery: take it from the standard package of the SAME
        # build, which is sha256-checked like everything else. All of it: without the expected
        # file the battery cannot judge itself (it exits 3), and without dive-capture it skips the
        # screen step.
        $std = Get-Package $tag "standard"
        New-Item -ItemType Directory -Force -Path (Join-Path $root "scripts") | Out-Null
        Copy-Item -LiteralPath (Join-Path $std "scripts\gpu-validate.ps1") -Destination $script -Force
        $expected = Join-Path $std "scripts\gpu-validate-expected.json"
        if (Test-Path -LiteralPath $expected) { Copy-Item -LiteralPath $expected -Destination (Join-Path $root "scripts") -Force }
        $dives = Join-Path $std "scripts\dive-capture"
        if (Test-Path -LiteralPath $dives) { Copy-Item -LiteralPath $dives -Destination (Join-Path $root "scripts") -Recurse -Force }
    }
    $label = [string](Get-Field $r "label" "")
    if (-not $label) { $label = "$($Computer.ToLower())-$tag-$package" }
    if ($label -notmatch '^[A-Za-z0-9._-]{1,64}$') { Stop-Refused "bad label: $label" }
    $status.build = $tag; $status.package = $package
    $psHost = (Get-Process -Id $PID).Path
    $argv = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$script`"", "-Label", $label, "-Out", "`"$dir`"",
        "-BuildId", "`"$(Join-Path (Join-Path (Join-Path $Share 'builds') $tag) 'BUILD-ID.txt')`"")
    if ([bool](Get-Field $r "quick" $false)) { $argv += "-Quick" }
    # v42: the card the battery runs on (its windowed steps), for a build whose battery can pin one.
    $adapter = [string](Get-Field $r "adapter" "")
    if ($adapter) {
        if ($adapter -notmatch '^[A-Za-z0-9_.-]{1,64}$') { Stop-Refused "adapter must be a word such as 6800 or 1 (a number from --list-adapters, or part of a card's name)" }
        if ((Get-Content -LiteralPath $script -Raw) -notmatch '\[string\]\$Adapter') { Stop-Refused "this build's battery cannot pin a card (its gpu-validate.ps1 has no -Adapter)" }
        $argv += @("-Adapter", $adapter)
        $status.adapter = $adapter
    }
    $local = Join-Path $Work $status.id
    New-Item -ItemType Directory -Force -Path $local | Out-Null
    $timeout = [math]::Min([int](Get-Field $r "timeout_min" 90), 240)
    Write-JsonFile (Join-Path $dir "status.json") $status
    $res = Invoke-Bounded -File $psHost -Arguments $argv -Cwd $root -Out (Join-Path $local "console.txt") -Err (Join-Path $local "console.err") -TimeoutMin $timeout -Hidden
    Copy-Item (Join-Path $local "console.txt") (Join-Path $dir "battery-console.txt") -ErrorAction SilentlyContinue
    $status.runs = @([ordered]@{ build = $tag; package = $package; exit = $res.exit; seconds = $res.seconds; timed_out = $res.timed_out })
    if ($res.timed_out) { throw "the battery overran its $timeout min timeout and was stopped" }
    # Each step's exit code, from the bundle's own summary, so a reader need not open it to triage.
    $bundle = Get-ChildItem -LiteralPath $dir -Directory -Filter "validate-*" -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $bundle) { throw "the battery produced no bundle in $dir (see battery-console.txt)" }
    $status.bundle = $bundle.Name
    $status.screens = @(Get-Screens)
    $steps = [ordered]@{}
    foreach ($l in @(Get-Content -LiteralPath (Join-Path $bundle.FullName "summary.txt") -ErrorAction SilentlyContinue)) {
        if ($l -match '^(build-id|gputest|selftest|live-res|bench-matrix|livetest|uitest|recordtest|screen|regime)\s+(-?[0-9]+)\s') { $steps[$Matches[1]] = [int]$Matches[2] }
    }
    $status.steps = $steps
    $status.detail = (@($steps.Keys) | ForEach-Object { "$_ $($steps[$_])" }) -join ", "
}

# A harness that opens a window renders the SESSION's view: --center/--zoom are read only by the
# headless modes. So a request's "view" becomes a session.toml in the run's fresh config dir, built
# from the committed corpus template (published beside this agent as session-template.toml, so it
# follows the app's schema without a new agent) with only the view keys pinned. Returns $null when
# the request has no view.
function New-ViewSession($r) {
    $v = Get-Field $r "view" $null
    if ($null -eq $v) { return $null }
    $num = '^-?[0-9]+(\.[0-9]+)?([eE][-+]?[0-9]+)?$'
    $re = [string](Get-Field $v "center_re" ""); $im = [string](Get-Field $v "center_im" "")
    if ($re -notmatch $num -or $re.Length -gt 5000 -or $im -notmatch $num -or $im.Length -gt 5000) { Stop-Refused "view.center_re/center_im must be decimal numbers of at most 5000 characters" }
    $log2 = 0.0
    if (-not [double]::TryParse([string](Get-Field $v "upp_log2" ""), [Globalization.NumberStyles]::Float, [Globalization.CultureInfo]::InvariantCulture, [ref]$log2) -or $log2 -lt -1000000 -or $log2 -gt 10) {
        Stop-Refused "view.upp_log2 must be a number (log2 of the complex units per pixel, as in a .fdn)"
    }
    $maxIter = [long](Get-Field $v "max_iter" 1000)
    if ($maxIter -lt 1 -or $maxIter -gt 100000000) { Stop-Refused "view.max_iter must be 1..100000000" }
    $auto = [bool](Get-Field $v "auto_iter" $true)
    $aa = [int](Get-Field $v "aa" 2)
    if ($aa -lt 1 -or $aa -gt 4) { Stop-Refused "view.aa must be 1..4" }
    $tmplPath = Join-Path (Join-Path $Field "setup") "session-template.toml"
    if (-not (Test-Path -LiteralPath $tmplPath)) { throw "no session template at $tmplPath" }
    $tmpl = Get-Content -LiteralPath $tmplPath -Raw
    $e2 = [math]::Floor($log2)
    $inv = [Globalization.CultureInfo]::InvariantCulture
    $pins = [ordered]@{
        center_x = ([double]::Parse($re, $inv)).ToString("R", $inv); center_y = ([double]::Parse($im, $inv)).ToString("R", $inv)
        center_x_str = "`"$re`""; center_y_str = "`"$im`""
        units_per_pixel = ([math]::Pow(2.0, $log2 - $e2)).ToString("R", $inv); units_per_pixel_e = "$e2"
        max_iter = "$maxIter"; auto_iter = $(if ($auto) { "true" } else { "false" }); aa = "$aa"
    }
    foreach ($k in $pins.Keys) {
        if ($tmpl -notmatch "(?m)^$k = ") { throw "the session template has no '$k' key - it no longer matches the app" }
        $tmpl = [regex]::Replace($tmpl, "(?m)^$k = .*$", "$k = $($pins[$k])")
    }
    return $tmpl
}

# The diagnostic INSTRUMENTS a request may arm (DIAGNOSTICS.md, "Environment variables"): the first
# two put the live path in a regime that has killed devices, on purpose; PASS_CLOCK only observes
# (v7). Integer values only; nothing else from a request ever reaches the environment - except
# FRACTADYNE_TRACE (v13), which also only observes: ONE trace category, by name, from $TraceCats -
# and FRACTADYNE_ZOOMTEST_HOME_SHOTS (v32), seconds between window captures (observes only); and
# (v33) FRACTADYNE_DIVETEST_GLIDE, the zoom rate a --divetest glides at, and FRACTADYNE_NO_PREFETCH,
# the reference lookahead off (that harness's baseline).
# (v34) WGPU_BACKEND, the graphics API the app opens: vulkan, gl or dx12 - which of a machine's
# drivers a start-up problem is in (Eris, 2026-11-08: no Vulkan, and OpenGL died at start-up).
# (v35) RUST_LOG, which libraries print their own log to stderr and how much (observes only):
# comma-separated TARGET=LEVEL, TARGET or LEVEL, a target being a crate path (wgpu_hal::gles), a
# level one of $RustLogLevels. Nothing else: no spaces, no '/' filter, no other characters. Eris,
# 2026-11-09: OpenGL died with an access violation 7 s into start-up, and only wgpu_hal's debug
# log says which shader it was compiling.
# (v39) FRACTADYNE_UITEST_ONLY, which steps of a --uitest walk run: names or parts of names,
# comma-separated, lower case, digits and hyphens (formula-apply-async).
$InstrumentEnv = @("FRACTADYNE_REF_ESCAPE_AT", "FRACTADYNE_BLA_DROP_FRAMES", "FRACTADYNE_PASS_CLOCK", "FRACTADYNE_SEED_BUDGET", "FRACTADYNE_TRACE", "FRACTADYNE_ZOOMTEST_HOME_SHOTS", "FRACTADYNE_DIVETEST_GLIDE", "FRACTADYNE_NO_PREFETCH", "WGPU_BACKEND", "RUST_LOG", "FRACTADYNE_UITEST_ONLY")
$TraceCats = @("live", "gpu", "tile", "glide", "ref", "req", "idle")
$RustLogLevels = @("off", "error", "warn", "info", "debug", "trace")

# (v35) Whether a RUST_LOG value is one this agent passes on (see $InstrumentEnv).
function Test-RustLog([string]$v) {
    if (-not $v -or $v.Length -gt 200) { return $false }
    foreach ($d in $v.Split(',')) {
        if ($RustLogLevels -ccontains $d) { continue }
        if ($d -cnotmatch '^([a-z][a-z0-9_]*(::[a-z][a-z0-9_]*)*)(=([a-z]+))?$') { return $false }
        if ($Matches[4] -and ($RustLogLevels -cnotcontains $Matches[4])) { return $false }
    }
    return $true
}

function Get-RequestEnv($r) {
    $e = Get-Field $r "env" $null
    $out = [ordered]@{}
    if ($null -eq $e) { return $out }
    foreach ($p in $e.PSObject.Properties) {
        if ($InstrumentEnv -notcontains $p.Name) { Stop-Refused "env $($p.Name) is not an allowed instrument ($($InstrumentEnv -join ', '))" }
        if ($p.Name -eq "FRACTADYNE_TRACE") {
            if ($TraceCats -cnotcontains [string]$p.Value) { Stop-Refused "env FRACTADYNE_TRACE must be one of: $($TraceCats -join ', ')" }
        }
        elseif ($p.Name -eq "FRACTADYNE_ZOOMTEST_HOME_SHOTS") {
            if ([string]$p.Value -notmatch '^[0-9]{1,3}(\.[0-9]{1,3})?$') { Stop-Refused "env FRACTADYNE_ZOOMTEST_HOME_SHOTS must be seconds, e.g. 0.25" }
        }
        elseif ($p.Name -eq "FRACTADYNE_DIVETEST_GLIDE") {
            if ([string]$p.Value -notmatch '^[0-9]{1,3}(\.[0-9]{1,3})?$') { Stop-Refused "env FRACTADYNE_DIVETEST_GLIDE must be a zoom rate, e.g. 4" }
        }
        elseif ($p.Name -eq "WGPU_BACKEND") {
            if (@("vulkan", "gl", "dx12") -cnotcontains [string]$p.Value) { Stop-Refused "env WGPU_BACKEND must be vulkan, gl or dx12" }
        }
        elseif ($p.Name -eq "FRACTADYNE_UITEST_ONLY") {
            if ([string]$p.Value -cnotmatch '^[a-z0-9-]{1,40}(,[a-z0-9-]{1,40}){0,15}$') { Stop-Refused "env FRACTADYNE_UITEST_ONLY must be step names, comma-separated (lower case, digits and hyphens)" }
        }
        elseif ($p.Name -eq "RUST_LOG") {
            if (-not (Test-RustLog ([string]$p.Value))) { Stop-Refused "env RUST_LOG must be TARGET=LEVEL, TARGET or LEVEL, comma-separated (a target like wgpu_hal::gles, a level one of: $($RustLogLevels -join ', '))" }
        }
        elseif ([string]$p.Value -notmatch '^[0-9]{1,9}$') { Stop-Refused "env $($p.Name) must be a whole number" }
        $out[$p.Name] = [string]$p.Value
    }
    return $out
}

function Invoke-Harness($r, [string]$dir, $status) {
    $package = [string](Get-Field $r "package" "standard")
    $session = New-ViewSession $r
    $instr = Get-RequestEnv $r
    $status.env = $instr
    # v24: record the run's lifted live decisions (design/live-render-robustness.md W5) - a field
    # capture that `fractadyne --replay` recomputes on another machine. The file is the agent's.
    $recordDecide = [bool](Get-Field $r "record_decide" $false)
    $status.record_decide = $recordDecide
    # v33: sample each run's threads while it runs (threads.csv; observes only).
    $sampleThreads = [bool](Get-Field $r "sample_threads" $false)
    $status.sample_threads = $sampleThreads
    # v38: each run after the first starts with the previous run's config folder, its logs left
    # behind (what one launch saved, the next reads: the speed check's speed-checks.toml).
    $carryConfig = [bool](Get-Field $r "carry_config" $false)
    $status.carry_config = $carryConfig
    $prevCfg = $null
    $builds = @(Get-Field $r "builds" @())
    if ($builds.Count -eq 0) { $builds = @([string](Get-Field $r "build" "latest")) }
    if ($builds.Count -gt 4) { Stop-Refused "at most 4 builds per request" }
    $tags = @($builds | ForEach-Object { Resolve-Tag ([string]$_) })
    $repeat = [int](Get-Field $r "repeat" 1)
    if ($repeat -lt 1 -or $repeat -gt 10) { Stop-Refused "repeat must be 1..10" }
    $argv = @(@(Get-Field $r "args" @()) | ForEach-Object { [string]$_ })
    $timeout = [math]::Min([int](Get-Field $r "timeout_min" 30), 180)
    # Validate against every build BEFORE running any, so a bad request fails fast.
    $roots = @{}
    foreach ($t in $tags) { $roots[$t] = Get-Package $t $package; $null = Resolve-HarnessArgs $argv $roots[$t] }
    $status.package = $package; $status.runs = @()
    $n = 0
    for ($rep = 1; $rep -le $repeat; $rep++) {
        foreach ($t in $tags) {   # interleaved: A, B, A, B ...
            $n++
            $name = "run-{0:D2}-{1}" -f $n, $t
            $local = Join-Path (Join-Path $Work $status.id) $name
            $cfgDir = Join-Path $local "config"
            New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null
            if ($carryConfig -and $prevCfg -and (Test-Path -LiteralPath $prevCfg)) {
                Get-ChildItem -LiteralPath $prevCfg -Force | Where-Object { $_.Name -ne "logs" } | Copy-Item -Destination $cfgDir -Recurse -Force -ErrorAction SilentlyContinue
            }
            $prevCfg = $cfgDir
            if ($session) { [IO.File]::WriteAllText((Join-Path $cfgDir "session.toml"), $session, $Utf8) }
            $exe = Join-Path $roots[$t] "fractadyne.exe"
            $resolved = Resolve-HarnessArgs $argv $roots[$t]
            # v18: a shot's image goes into this run's folder, never a path from the request.
            $shotPng = Join-Path $local "shot.png"
            if ($resolved -contains "--shot") { $resolved += @("--out", $shotPng) }
            # v19: a tour's frames likewise, into this run's folder.
            $framesDir = Join-Path $local "frames"
            if ($resolved -contains "--render-tour") { $resolved += @("--out", $framesDir) }
            # v33: a divetest's report likewise.
            $diveJson = Join-Path $local "divetest.json"
            if ($resolved -contains "--divetest") { $resolved += @("--out", $diveJson) }
            # v41: the coloring matrix's folder likewise.
            $matrixDir = Join-Path $local "coloring-matrix"
            if ($resolved -contains "--coloring-matrix") { $resolved += @("--out", $matrixDir) }
            # v39: a UI walk's folder and a live export's file likewise: each right after its flag.
            $uitestDir = Join-Path $local "uitest"
            $exportLive = Join-Path $local "export-live.png"
            $resolved = @(foreach ($a in $resolved) {
                $a
                if ($a -ceq "--uitest") { $uitestDir }
                elseif ($a -ceq "--export-live") { $exportLive }
            })
            $threadsCsv = if ($sampleThreads) { Join-Path $local "threads.csv" } else { "" }
            $status.detail = "$name of $($repeat * $tags.Count): fractadyne $($argv -join ' ')"
            Write-JsonFile (Join-Path $dir "status.json") $status
            $env:FRACTADYNE_CONFIG_DIR = $cfgDir
            $env:FRACTADYNE_NO_SOUND = "1"
            foreach ($k in $InstrumentEnv) { Remove-Item "Env:$k" -ErrorAction SilentlyContinue }
            foreach ($k in $instr.Keys) { Set-Item "Env:$k" $instr[$k] }
            $decideFile = Join-Path $local "decide.jsonl"
            Remove-Item Env:FRACTADYNE_RECORD_DECIDE -ErrorAction SilentlyContinue
            if ($recordDecide) { $env:FRACTADYNE_RECORD_DECIDE = $decideFile }
            $idle0 = [FdField]::IdleSeconds()
            $screens = @(Get-Screens)
            $res = Invoke-Bounded -File $exe -Arguments @($resolved | ForEach-Object { Format-Arg $_ }) -Cwd $local -Out (Join-Path $local "stdout.txt") -Err (Join-Path $local "stderr.txt") -TimeoutMin $timeout -ThreadsCsv $threadsCsv
            # Only meaningful when the idle wait is on: with it off (-IdleMinutes 0, e.g. behind a
            # KVM switch that sends input of its own) every run would read as "used".
            $touched = if ($IdleMinutes -gt 0 -and $idle0 -ge 0) { [FdField]::IdleSeconds() -lt $res.seconds } else { $null }
            Remove-Item Env:FRACTADYNE_CONFIG_DIR -ErrorAction SilentlyContinue
            foreach ($k in $InstrumentEnv) { Remove-Item "Env:$k" -ErrorAction SilentlyContinue }
            Remove-Item Env:FRACTADYNE_RECORD_DECIDE -ErrorAction SilentlyContinue
            # Deliver: the output, and the logs (fractadyne.log, frames.bin/.jsonl, any crash report).
            $to = Join-Path $dir $name
            New-Item -ItemType Directory -Force -Path $to | Out-Null
            $o = Join-Path $to "output.txt"
            Get-Content (Join-Path $local "stdout.txt") -Encoding utf8 -ErrorAction SilentlyContinue | Out-File $o -Encoding utf8
            "", "--- stderr ---" | Out-File $o -Encoding utf8 -Append
            Get-Content (Join-Path $local "stderr.txt") -Encoding utf8 -ErrorAction SilentlyContinue | Out-File $o -Encoding utf8 -Append
            foreach ($logs in @((Join-Path $cfgDir "logs"), (Join-Path $local "logs"))) {
                if (Test-Path $logs) { Copy-Item -Path (Join-Path $logs "*") -Destination $to -Recurse -Force -ErrorAction SilentlyContinue }
            }
            if (Test-Path -LiteralPath $shotPng) { Copy-Item -LiteralPath $shotPng -Destination $to -Force }
            foreach ($f in @($diveJson, $threadsCsv)) { if ($f -and (Test-Path -LiteralPath $f)) { Copy-Item -LiteralPath $f -Destination $to -Force } }
            # v39: a live export's file, a benchmark's report and a UI walk's bundle.
            foreach ($f in @($exportLive, (Join-Path $local "fractadyne_benchmark.txt"))) {
                if ((Test-Path -LiteralPath $f) -and (Get-Item -LiteralPath $f).Length -le 1GB) { Copy-Item -LiteralPath $f -Destination $to -Force }
            }
            foreach ($bundle in @($uitestDir, $matrixDir)) {
                if (-not (Test-Path -LiteralPath $bundle)) { continue }
                $leaf = Split-Path $bundle -Leaf
                $bytes = (Get-ChildItem -LiteralPath $bundle -Recurse -File -ErrorAction SilentlyContinue | Measure-Object -Property Length -Sum).Sum
                if ($bytes -le 1GB) { Copy-Item -LiteralPath $bundle -Destination $to -Recurse -Force -ErrorAction SilentlyContinue }
                else { "${leaf}: $bytes bytes, over 1 GB, not copied" | Out-File (Join-Path $to "$leaf-not-copied.txt") -Encoding utf8 }
            }
            # v32: a --zoomtest run's window captures (FRACTADYNE_ZOOMTEST_HOME_SHOTS / _CLICK_SHOTS), into shots/.
            if ($resolved -contains "--zoomtest") {
                $caps = @(Get-ChildItem -LiteralPath $local -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^(home|click)-shot-[0-9]+-f[0-9]+\.png$' })
                if ($caps.Count -gt 0) {
                    $sto = Join-Path $to "shots"
                    New-Item -ItemType Directory -Force -Path $sto | Out-Null
                    $capBytes = ($caps | Measure-Object -Property Length -Sum).Sum
                    if ($capBytes -le 1GB) { $caps | Copy-Item -Destination $sto -Force }
                    else { "$($caps.Count) captures, $capBytes bytes: over 1 GB, not copied" | Out-File (Join-Path $sto "not-copied.txt") -Encoding utf8 }
                }
            }
            # v24: the decision recording.
            if ($recordDecide) {
                if (Test-Path -LiteralPath $decideFile) {
                    $len = (Get-Item -LiteralPath $decideFile).Length
                    if ($len -le 2GB) { Copy-Item -LiteralPath $decideFile -Destination $to -Force }
                    else { "decide.jsonl: $len bytes, over 2 GB, not copied" | Out-File (Join-Path $to "decide-not-copied.txt") -Encoding utf8 }
                }
                else { "decide.jsonl: the run wrote none (a build without FRACTADYNE_RECORD_DECIDE, before 0.3.0-beta.19.dev.8?)" | Out-File (Join-Path $to "decide-not-copied.txt") -Encoding utf8 }
            }
            # v21: a --render's image (written into the run's folder: fractadyne_render.png).
            if ($resolved -contains "--render") {
                Get-ChildItem -LiteralPath $local -Filter "*.png" -File -ErrorAction SilentlyContinue | Where-Object { $_.Length -le 1GB } | Copy-Item -Destination $to -Force
            }
            # v44: a --render-iter's iteration data (fractadyne_iter.exr in the run's folder).
            if ($resolved -contains "--render-iter") {
                Get-ChildItem -LiteralPath $local -Filter "*.exr" -File -ErrorAction SilentlyContinue | Where-Object { $_.Length -le 1GB } | Copy-Item -Destination $to -Force
            }
            if (Test-Path -LiteralPath $framesDir) {
                $pngs = @(Get-ChildItem -LiteralPath $framesDir -Filter "*.png" -File -ErrorAction SilentlyContinue)
                $bytes = ($pngs | Measure-Object -Property Length -Sum).Sum
                $fto = Join-Path $to "frames"
                New-Item -ItemType Directory -Force -Path $fto | Out-Null
                if ($bytes -le 4GB) { $pngs | Copy-Item -Destination $fto -Force }
                else { "$($pngs.Count) frames, $bytes bytes: over 4 GB, not copied" | Out-File (Join-Path $fto "not-copied.txt") -Encoding utf8 }
                Copy-Item -LiteralPath (Join-Path $framesDir "render-status.txt") -Destination $fto -Force -ErrorAction SilentlyContinue
                $farm = Join-Path $framesDir "farm"
                if (Test-Path -LiteralPath $farm) {
                    $ffto = Join-Path $to "farm"
                    New-Item -ItemType Directory -Force -Path $ffto | Out-Null
                    foreach ($f in @("job.toml", "done.jsonl", "events.jsonl", "status.toml", "metrics.jsonl")) {
                        Copy-Item -LiteralPath (Join-Path $farm $f) -Destination $ffto -Force -ErrorAction SilentlyContinue
                    }
                }
                $clientLogs = Join-Path $cfgDir "farm\local-gpus\client\logs"
                if (Test-Path -LiteralPath $clientLogs) { Copy-Item -Path $clientLogs -Destination (Join-Path $to "client-logs") -Recurse -Force -ErrorAction SilentlyContinue }
            }
            # A staged view the app did not LOAD (it falls back to defaults on a file it cannot
            # parse) means the run measured the wrong view - say so, do not pass it off.
            $sessionLoaded = $null
            if ($session) {
                $sessionLoaded = [bool](Select-String -Path (Join-Path $to "fractadyne.log") -Pattern 'session: .* loaded' -Quiet -ErrorAction SilentlyContinue)
            }
            $status.runs += [ordered]@{ run = $name; build = $t; exit = $res.exit; seconds = $res.seconds; timed_out = $res.timed_out; input_during_run = $touched; screens = $screens; view_loaded = $sessionLoaded }
            if ($session -and -not $sessionLoaded) { Write-JsonFile (Join-Path $dir "status.json") $status; throw "$name did not load the staged view (no 'session: ... loaded' in its log) - its result is for the wrong view" }
            Write-JsonFile (Join-Path $dir "status.json") $status
        }
    }
    $status.detail = "$($status.runs.Count) run(s), exit codes: " + ((@($status.runs) | ForEach-Object { if ($_.timed_out) { "timeout" } else { $_.exit } }) -join " ")
}

# v14: be ONE render client of a farm controller for one job. The request names the controller
# (HOST:PORT) and carries the farm key; the client dials out, so this machine opens no port. The key
# goes to a file in the run's local folder (deleted with it) and is redacted from the request copy in
# the results. --one-job makes the client exit when the controller closes the job; the timeout bounds
# it otherwise (a controller that never starts the job, or never finishes it).
function Invoke-FarmClient($r, [string]$dir, $status) {
    $tag = Resolve-Tag ([string](Get-Field $r "build" "latest"))
    $package = [string](Get-Field $r "package" "standard")
    $controller = [string](Get-Field $r "controller" "")
    if ($controller -notmatch '^[A-Za-z0-9.-]{1,253}:[0-9]{1,5}$') { Stop-Refused "controller must be HOST:PORT" }
    $key = [string](Get-Field $r "farm_key" "")
    if ($key -notmatch '^fdn1-[a-z2-7-]{50,90}$') { Stop-Refused "farm_key is not a farm key (fdn1-...)" }
    # A farm job is a whole tour render, which can run most of a day (v17; was 4 h). The controller
    # re-queues a client's unfinished frames whenever it stops, so the ceiling only bounds a lost job.
    $timeout = [math]::Min([int](Get-Field $r "timeout_min" 60), 1440)
    # v17: which of this machine's GPUs serve the job, each as its own session (--adapters): "all", or
    # the numbers --list-adapters prints.
    $adapters = [string](Get-Field $r "adapters" "")
    if ($adapters -and $adapters -notmatch '^(all|[0-9]{1,2}(,[0-9]{1,2}){0,7})$') { Stop-Refused "adapters must be 'all' or GPU numbers such as 0,1" }
    $root = Get-Package $tag $package
    $status.build = $tag; $status.package = $package
    $local = Join-Path (Join-Path $Work $status.id) "client"
    $cfgDir = Join-Path $local "config"
    New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null
    $keyFile = Join-Path $local "farm-key.txt"
    [IO.File]::WriteAllText($keyFile, "$key`n", [Text.Encoding]::ASCII)
    $argv = @("--render-client", $controller, "--farm-key-file", $keyFile, "--name", $Computer, "--one-job")
    # Share mode: this machine's path to the share is the agent's own share root; the controller
    # names the same folder by its own path to it.
    if ([bool](Get-Field $r "share" $false)) { $argv += @("--share-root", $Share) }
    if ($adapters) { $argv += @("--adapters", $adapters) }
    $status.detail = "render client of $controller ($tag)"
    Write-JsonFile (Join-Path $dir "status.json") $status
    $env:FRACTADYNE_CONFIG_DIR = $cfgDir
    $env:FRACTADYNE_NO_SOUND = "1"
    foreach ($k in $InstrumentEnv) { Remove-Item "Env:$k" -ErrorAction SilentlyContinue }
    $screens = @(Get-Screens)
    try {
        # On request, discovery first: which controllers answer this machine's broadcast. The client
        # below still dials the address it was given.
        if ([bool](Get-Field $r "discover" $false)) {
            $d = Invoke-Bounded -File (Join-Path $root "fractadyne.exe") -Arguments @("--discover") -Cwd $local -Out (Join-Path $local "discover.txt") -Err (Join-Path $local "discover-err.txt") -TimeoutMin 2
            $status.discover_exit = $d.exit
        }
        $res = Invoke-Bounded -File (Join-Path $root "fractadyne.exe") -Arguments @($argv | ForEach-Object { Format-Arg $_ }) -Cwd $local -Out (Join-Path $local "stdout.txt") -Err (Join-Path $local "stderr.txt") -TimeoutMin $timeout
    }
    finally {
        Remove-Item Env:FRACTADYNE_CONFIG_DIR -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $keyFile -Force -ErrorAction SilentlyContinue
    }
    # Deliver: the client's output, its own log, and each render process's log (the self-check's
    # and every job's). Never the key, never frames (those went to the controller).
    $to = Join-Path $dir "farm-client"
    New-Item -ItemType Directory -Force -Path $to | Out-Null
    $o = Join-Path $to "output.txt"
    Get-Content (Join-Path $local "stdout.txt") -Encoding utf8 -ErrorAction SilentlyContinue | Out-File $o -Encoding utf8
    "", "--- stderr ---" | Out-File $o -Encoding utf8 -Append
    Get-Content (Join-Path $local "stderr.txt") -Encoding utf8 -ErrorAction SilentlyContinue | Out-File $o -Encoding utf8 -Append
    if (Test-Path (Join-Path $local "discover.txt")) { Copy-Item -LiteralPath (Join-Path $local "discover.txt") -Destination (Join-Path $to "discover.txt") -Force }
    if (Test-Path (Join-Path $cfgDir "logs")) { Copy-Item -Path (Join-Path $cfgDir "logs") -Destination (Join-Path $to "client-logs") -Recurse -Force -ErrorAction SilentlyContinue }
    foreach ($j in @(Get-ChildItem -LiteralPath (Join-Path $cfgDir "farm\jobs") -Directory -ErrorAction SilentlyContinue)) {
        $jl = Join-Path $j.FullName "cfg\logs"
        if (Test-Path $jl) { Copy-Item -Path $jl -Destination (Join-Path $to ("job-" + $j.Name + "-logs")) -Recurse -Force -ErrorAction SilentlyContinue }
    }
    $status.runs = @([ordered]@{ run = "farm-client"; build = $tag; exit = $res.exit; seconds = $res.seconds; timed_out = $res.timed_out; screens = $screens })
    if ($res.timed_out) { throw "the client did not finish its job within the $timeout min timeout and was stopped" }
    $status.detail = "render client of $controller ($tag): exit $($res.exit)"
}

function Invoke-Events($r, [string]$dir, $status) {
    $days = [int](Get-Field $r "days" 30)
    if ($days -lt 1 -or $days -gt 365) { Stop-Refused "days must be 1..365" }
    $since = (Get-Date).AddDays(-$days)
    # One query per provider: a provider this machine does not have (nvlddmkm on an AMD box) makes
    # a combined query fail outright.
    $queries = @(
        @{ LogName = "System"; Id = 4101 },                        # "Display driver ... stopped responding and has successfully recovered" (a TDR)
        @{ LogName = "System"; ProviderName = "Display" },
        @{ LogName = "System"; ProviderName = "amdkmdag" },
        @{ LogName = "System"; ProviderName = "amdwddmg" },
        @{ LogName = "System"; ProviderName = "nvlddmkm" },
        @{ LogName = "System"; ProviderName = "Microsoft-Windows-Kernel-Power"; Id = 41 },   # rebooted without a clean shutdown
        @{ LogName = "Application"; ProviderName = "Windows Error Reporting" },
        @{ LogName = "Application"; ProviderName = "Application Error" },
        @{ LogName = "Application"; ProviderName = "Application Hang" })
    $seen = @{}; $rows = @(); $absent = @()
    foreach ($q in $queries) {
        $q.StartTime = $since
        # A provider this machine lacks THROWS, even under SilentlyContinue ("The parameter is
        # incorrect" - measured on the dev box for amdkmdag). Skip it, and say which.
        try { $found = @(Get-WinEvent -FilterHashtable $q -ErrorAction SilentlyContinue) }
        catch { if ($q.ContainsKey("ProviderName")) { $absent += $q.ProviderName }; continue }
        foreach ($e in $found) {
            if ($null -eq $e) { continue }
            $key = "$($e.LogName)/$($e.RecordId)"
            if ($seen.ContainsKey($key)) { continue }
            $seen[$key] = $true
            # Crash reports and hangs: only a GPU reset (LiveKernelEvent) or this app's own.
            if ($e.LogName -eq "Application" -and ([string]$e.Message) -notmatch 'LiveKernelEvent|fractadyne') { continue }
            $rows += $e
        }
    }
    $rows = @($rows | ForEach-Object {
            $msg = ([string]$_.Message) -replace '\s+', ' '
            # Some driver events carry no message text on this machine (nvlddmkm 153 on the dev
            # box): their raw data is then the only content.
            if (-not $msg.Trim()) { $msg = "[data] " + ((@($_.Properties) | ForEach-Object { [string]$_.Value }) -join " | ") }
            if ($msg.Length -gt 600) { $msg = $msg.Substring(0, 600) + '...' }
            $kind = if ($_.LogName -eq "System") { "driver" } elseif ($msg -match 'LiveKernelEvent') { "gpu-reset" } else { "app-crash" }
            [ordered]@{ time = $_.TimeCreated.ToString("yyyy-MM-dd HH:mm:ss"); kind = $kind; log = $_.LogName; provider = $_.ProviderName; id = $_.Id; level = $_.LevelDisplayName; message = $msg }
        })
    $rows = @($rows | Sort-Object { $_.time })
    Write-JsonFile (Join-Path $dir "events.json") $rows
    $fmt = { "{0}  {1} {2}  {3}" -f $_.time, $_.provider, $_.id, $_.message }
    $drv = @($rows | Where-Object { $_.kind -eq "driver" })
    $lke = @($rows | Where-Object { $_.kind -eq "gpu-reset" })
    $app = @($rows | Where-Object { $_.kind -eq "app-crash" })
    $txt = @("Display-driver and crash events, last $days days, on $Computer")
    if ($absent.Count -gt 0) { $txt += "(no such event provider on this machine: $($absent -join ', '))" }
    $txt += "", "Display-driver events (System log): $($drv.Count)"
    $txt += ($drv | ForEach-Object $fmt)
    # Windows Error Reporting logs a LiveKernelEvent (a GPU reset, among others) once per report
    # ATTEMPT, so one reset can appear many times: by code first (141 = a GPU engine timeout), then
    # the newest in full.
    $txt += "", "LiveKernelEvent reports (Windows Error Reporting): $($lke.Count)"
    $txt += ($lke | Group-Object { if ($_.message -match 'P1: (\S+)') { $Matches[1] } else { "?" } } | ForEach-Object {
            "  code {0,-5} x{1,-6} first {2}  last {3}" -f $_.Name, $_.Count, ($_.Group | Select-Object -First 1).time, ($_.Group | Select-Object -Last 1).time })
    $txt += "  newest 20:"
    $txt += ($lke | Select-Object -Last 20 | ForEach-Object $fmt)
    # Fractadyne's own crash and hang reports. On a machine that runs --recordtest these are mostly
    # its deliberate abort child, one per run - so the count, and only the newest in full.
    $txt += "", "Fractadyne crash/hang reports: $($app.Count) (newest 20 below; all are in events.json)"
    $txt += ($app | Select-Object -Last 20 | ForEach-Object $fmt)
    # The driver's own dumps of a GPU reset. Usually readable only by an administrator - said so
    # rather than reported as "none".
    $lkr = Join-Path $env:SystemRoot "LiveKernelReports"
    try {
        $dumps = @(Get-ChildItem -LiteralPath $lkr -Recurse -Filter "*.dmp" -ErrorAction Stop | Where-Object { $_.LastWriteTime -ge $since })
        $txt += "", "LiveKernelReports dumps since then: $($dumps.Count)"
        $txt += ($dumps | ForEach-Object { "  {0:yyyy-MM-dd HH:mm:ss}  {1}  {2:N0} bytes" -f $_.LastWriteTime, $_.FullName.Substring($lkr.Length + 1), $_.Length })
        $dumpNote = "$($dumps.Count) live-kernel dump(s)"
    }
    catch {
        $txt += "", "LiveKernelReports: not readable from this account ($($_.Exception.Message))"
        $dumpNote = "live-kernel dumps not readable"
    }
    $txt | Out-File (Join-Path $dir "events.txt") -Encoding utf8
    $status.detail = "$($drv.Count) driver event(s), $($lke.Count) LiveKernelEvent report(s), $($app.Count) Fractadyne crash report(s), $dumpNote"
}

# --- this machine's own app logs (v34) -------------------------------------------------------------------
# The log folder of the sessions this machine's USER ran (not the agent's runs, which come back with
# each job): fractadyne.log and the one before it, crash reports and the views written beside them,
# the start-up marker - every file written in the last DAYS days, each up to 200 MB, 1 GB in all. The
# way to see why the app died on a machine whose user is not at the dev box.
function Invoke-AppLogs($r, [string]$dir, $status) {
    $days = [int](Get-Field $r "days" 7)
    if ($days -lt 1 -or $days -gt 365) { Stop-Refused "days must be 1..365" }
    $since = (Get-Date).AddDays(-$days)
    $logs = Join-Path $env:APPDATA "Fractadyne\Fractadyne\config\logs"
    if (-not (Test-Path -LiteralPath $logs)) { $status.detail = "no Fractadyne log folder on this machine ($logs)"; return }
    $out = Join-Path $dir "app-logs"
    New-Item -ItemType Directory -Force -Path $out | Out-Null
    $files = @(Get-ChildItem -LiteralPath $logs -File -ErrorAction SilentlyContinue |
        Where-Object { $_.LastWriteTime -ge $since } | Sort-Object LastWriteTime)
    $total = 0L; $n = 0; $skipped = 0
    foreach ($f in $files) {
        if ($f.Length -gt 200MB -or $total + $f.Length -gt 1GB) { $skipped++; continue }
        Copy-Item -LiteralPath $f.FullName -Destination (Join-Path $out $f.Name) -Force
        $total += $f.Length; $n++
    }
    $list = @($files | ForEach-Object { "{0:yyyy-MM-dd HH:mm:ss}  {1,14:N0}  {2}" -f $_.LastWriteTime, $_.Length, $_.Name })
    $txt = @("Fractadyne log folder $logs on $($Computer): files written in the last $days days") + $list
    $txt | Out-File (Join-Path $dir "app-logs.txt") -Encoding utf8
    $status.detail = "$n file(s), $([math]::Round($total / 1MB, 1)) MB from $logs$(if ($skipped) { ", $skipped too large, listed only" })"
}

# --- self-update ----------------------------------------------------------------------------------------
# A newer agent published in <share>\field\setup\ replaces this one: copied over it, then this process
# exits and the scheduled task's 5-minute trigger starts the new one. This widens nothing: whoever can
# write the share can already publish a "build" this agent will run. Only ever between jobs.
function Test-SelfUpdate {
    $src = Join-Path (Join-Path $Field "setup") "field-agent.ps1"
    $self = Join-Path $Home_ "field-agent.ps1"
    if (-not (Test-Path -LiteralPath $src) -or -not (Test-Path -LiteralPath $self)) { return }
    $m = Select-String -LiteralPath $src -Pattern '^\$AgentVersion = ([0-9]+)' | Select-Object -First 1
    if (-not $m) { return }
    $v = [int]$m.Matches[0].Groups[1].Value
    if ($v -le $AgentVersion) { return }
    Copy-Item -LiteralPath $src -Destination $self -Force
    Write-Log "updated v$AgentVersion -> v$v from the share; exiting for the task to restart it"
    Write-Heartbeat "updating" "v$AgentVersion -> v$v; the task restarts it within 5 minutes"
    $mutex.ReleaseMutex()
    exit 0
}

# --- orphan recovery (v9) -------------------------------------------------------------------------------
# A job this agent claimed but never finished - the machine hung or restarted mid-run, which a
# device-loss run can do to the whole box (2026-09-27, the dead-man BEFORE arm) - leaves its claim in
# requests\ and its run folder in work\, and nothing ever finishes it. The app's log and frames.bin
# survive a crash by design, so copy what the run left to the share and close the job as failed.
# Only this process can hold the agent mutex, and jobs run inside the poll, so at poll time any claim
# with this computer's name is an orphan. Recovery runs no program, so it runs even while PAUSED.
function Invoke-OrphanRecovery {
    $suffix = ".claimed-$Computer"
    foreach ($c in @(Get-ChildItem -LiteralPath $ReqDir -Filter "*$suffix" -ErrorAction SilentlyContinue)) {
        $id = $c.Name.Substring(0, $c.Name.Length - $suffix.Length)
        if ($id -notmatch '^[0-9]{8}-[0-9]{6}-[a-z0-9]{4}$') { continue }
        $dir = Join-Path $ResDir $id
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $src = Join-Path $Work $id
        $n = 0
        if (Test-Path -LiteralPath $src) {
            Get-ChildItem -LiteralPath $src | Copy-Item -Destination $dir -Recurse -Force -ErrorAction SilentlyContinue
            $n = @(Get-ChildItem -LiteralPath $src -Recurse -File -ErrorAction SilentlyContinue).Count
        }
        $status = $null
        try { $status = Get-Content -LiteralPath (Join-Path $dir "status.json") -Raw -ErrorAction Stop | ConvertFrom-Json } catch { }
        if (-not $status) { $status = [pscustomobject]@{ id = $id; agent = $Computer } }
        $status | Add-Member -NotePropertyName state -NotePropertyValue "failed" -Force
        $status | Add-Member -NotePropertyName detail -NotePropertyValue ("interrupted: the agent restarted while this job ran (the machine hung or rebooted?); recovered $n file(s) from its run folder") -Force
        $status | Add-Member -NotePropertyName finished_utc -NotePropertyValue (Get-UtcStamp) -Force
        $status | Add-Member -NotePropertyName recovered_by -NotePropertyValue $AgentVersion -Force
        Write-JsonFile (Join-Path $dir "status.json") $status
        Remove-Item -LiteralPath $c.FullName -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $src -Recurse -Force -ErrorAction SilentlyContinue
        Write-Log "job $id recovered after an interruption: $n file(s) copied to the share"
    }
}

# --- one poll -----------------------------------------------------------------------------------------
function Invoke-Poll {
    if (-not (Test-Path -LiteralPath $Share)) { Write-Log "share $Share not reachable"; return }
    if (-not $Once) { Test-SelfUpdate }
    foreach ($d in @($ReqDir, $ResDir, $AgentDir)) { if (-not (Test-Path $d)) { New-Item -ItemType Directory -Force -Path $d | Out-Null } }
    Invoke-OrphanRecovery
    $pending = @(Get-MyRequests)
    if ((Test-Path (Join-Path $Field "PAUSE")) -or (Test-Path (Join-Path $Home_ "PAUSE"))) { Write-Heartbeat "paused" "a PAUSE file is present"; return }
    if ($pending.Count -eq 0) { Write-Heartbeat "idle" "no requests for $Computer"; return }
    # (v34) A request that only reads - this machine's app logs, its event log - opens no window and
    # runs nothing, so it does not wait for the machine to be free.
    $first = $null
    try { $first = [IO.File]::ReadAllText($pending[0].FullName) | ConvertFrom-Json } catch { }
    $passive = ($null -ne $first) -and (@("app-logs", "events") -contains [string](Get-Field $first "action" ""))
    if (-not $IgnoreIdle -and -not $passive) {
        if (Test-Locked) { Write-Heartbeat "waiting" "the workstation is locked"; return }
        $idle = [FdField]::IdleSeconds()
        if ($idle -ge 0 -and $idle -lt $IdleMinutes * 60) { Write-Heartbeat "waiting" ("in use - idle {0:N0} s of the {1} s required" -f $idle, ($IdleMinutes * 60)); return }
    }
    if (-not $passive -and @(Get-Process -Name fractadyne -ErrorAction SilentlyContinue).Count -gt 0) { Write-Heartbeat "waiting" "Fractadyne is open"; return }

    $f = $pending[0]
    $id = $f.BaseName
    $claimed = Join-Path $ReqDir "$id.claimed-$Computer"
    try { Move-Item -LiteralPath $f.FullName -Destination $claimed -ErrorAction Stop } catch { return }   # another agent took it
    $dir = Join-Path $ResDir $id
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    # The results copy never carries a farm key (a farm-client request's secret), whether the request
    # then runs, fails, or is refused - redacted in the text, so even a request that is not JSON.
    $text = [IO.File]::ReadAllText($claimed)   # UTF-8 (Get-Content in 5.1 would read it as ANSI)
    [IO.File]::WriteAllText((Join-Path $dir "request.json"), ($text -replace 'fdn1-[A-Za-z0-9-]+', '(redacted)'), $Utf8)
    $status = [ordered]@{ id = $id; state = "running"; agent = $Computer; agent_version = $AgentVersion; action = ""; detail = ""
        claimed_utc = Get-UtcStamp; finished_utc = ""; build = ""; package = ""; runs = @() }
    Write-Heartbeat "running" "" $id
    Write-Log "job $id claimed"
    [FdField]::KeepAwake()
    try {
        if ($id -notmatch '^[0-9]{8}-[0-9]{6}-[a-z0-9]{4}$') { Stop-Refused "bad request id: $id" }
        $r = Get-Content -LiteralPath $claimed -Raw | ConvertFrom-Json
        if ([int](Get-Field $r "schema" 0) -ne 1) { Stop-Refused "unknown request schema" }
        $status.action = [string](Get-Field $r "action" "")
        Write-JsonFile (Join-Path $dir "status.json") $status
        switch ($status.action) {
            "battery" { Invoke-Battery $r $dir $status }
            "harness" { Invoke-Harness $r $dir $status }
            "events" { Invoke-Events $r $dir $status }
            "app-logs" { Invoke-AppLogs $r $dir $status }
            "farm-client" { Invoke-FarmClient $r $dir $status }
            default { Stop-Refused "unknown action '$($status.action)'" }
        }
        $status.state = "done"
    }
    catch {
        $status.state = if ($_.Exception -is [FieldRefused]) { "rejected" } else { "failed" }
        $status.detail = "$($_.Exception.Message)"
        if ($status.state -eq "failed") { $status.where = "$($_.InvocationInfo.PositionMessage)`n$($_.ScriptStackTrace)" }
        Write-Log "job $id $($status.state): $_ | $($_.InvocationInfo.PositionMessage -replace '\s+', ' ')"
    }
    finally {
        [FdField]::AllowSleep()
        $status.finished_utc = Get-UtcStamp
        Write-JsonFile (Join-Path $dir "status.json") $status
        Remove-Item -LiteralPath $claimed -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath (Join-Path $Work $id) -Recurse -Force -ErrorAction SilentlyContinue
        Write-Heartbeat "idle" "finished $id ($($status.state))"
        Write-Log "job $id $($status.state)"
    }
}

Write-Log "agent v$AgentVersion started (pid $PID, share $Share, idle $IdleMinutes min$(if ($IgnoreIdle) { ', IGNORING IDLE' }))"
while ($true) {
    try { Invoke-Poll } catch { Write-Log "poll failed: $_" }
    if ($Once) { break }
    Start-Sleep -Seconds $PollSeconds
}
