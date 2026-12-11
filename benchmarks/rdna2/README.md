# MiniXS RDNA2 benchmark protocol

For the Windows performance experiment, see the [RDNA2 renderer modes](renderer.md).

For the diagnostic Windows build and one-session capture steps, see the [RDNA2 overhaul](overhaul.md).

Target Windows 11, Ryzen 7 5700X3D, Radeon RX 6900 XT 16 GB, 32 GB DDR4-3200 and a 2560×1440 output. Source baseline `bd01c3c1bf38f01c8ee3ce5c5198c5e37013c1b9`. See the [architecture audit, bottleneck hypotheses and roadmap](architecture.md), the [correctness matrix](correctness.md), and the [benchmark status and report form](report.md).

## Build and stage two Windows images

For the stock preflight, upstream published `MiniXS.exe` for this exact baseline commit. The annotated tag and successful release job both resolve to the pinned SHA. The downloaded executable matched the release metadata and `.sha256` sidecar at `bbd7609f1b63bbb5876464a7b7e13958cadf2594c74127d727a2cf80d8a92eac`. Its gameplay still needs verification on the target system. Use matching local release builds for a controlled source A/B if the toolchains differ. [Stock Windows release](https://github.com/Androtim/MiniXS/releases/tag/v2.1.2-rc.8) · [Windows release job](https://github.com/Androtim/MiniXS/actions/runs/48747388947)

Use an x64 Visual Studio Developer PowerShell with C++ Build Tools, MSVC, Windows SDK, Git, rustup, and PowerShell 7.4 or newer. Use identical host tools for both builds. Pin Microsoft DirectX Shader Compiler `v1.10.2611` x64 as used by the upstream CI fallback. Its `dxc_2026_11_26.zip` SHA-256 is `c3a3a2ae487b80907671eb2b141749a875fe316f50de228d1bf20eb96374f113`. Extract it outside the repository and keep `dxcompiler.dll` and `dxil.dll` in the vendor layout. [Upstream CI](../../.github/workflows/ci.yml) · [Microsoft DXC release](https://github.com/microsoft/DirectXShaderCompiler/releases/tag/v1.10.2611)

From the experimental checkout, add a detached baseline checkout on a Windows machine where both refs are present. Choose an absolute staging/evidence directory outside the repository and alongside its worktrees. Run the build block once per worktree with a different `$BenchArm` and the same `$BenchRoot` and `$env:DXC`.

```powershell
$BaselineSha = 'bd01c3c1bf38f01c8ee3ce5c5198c5e37013c1b9'
git worktree add --detach ..\minixs-rdna2-baseline $BaselineSha
```

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$BenchRoot = 'C:\MiniXS-RDNA2'  # Outside the source tree
$BenchArm = 'baseline'          # Use 'candidate' in the experimental checkout
$env:DXC = 'C:\Tools\dxc_2026_11_26\bin\x64\dxc.exe'
if (git status --porcelain) { throw 'Use a clean worktree for a measured build.' }
$env:MINIXS_GIT_SHA = (git rev-parse --short=7 HEAD).Trim()
$env:MINIXS_VERSION = '2.1.2-rc.8'
$env:CARGO_TARGET_DIR = Join-Path $BenchRoot "cargo-$BenchArm"
$ArmDir = Join-Path $BenchRoot $BenchArm
New-Item -ItemType Directory -Force $ArmDir | Out-Null
rustup toolchain install 1.98.1 --profile minimal --component clippy,rustfmt --target x86_64-pc-windows-msvc
rustc -Vv
cargo -V
& $env:DXC --version
cargo xtask policy
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked --bin MiniXS
$Exe = Join-Path $ArmDir 'MiniXS.exe'
Copy-Item (Join-Path $env:CARGO_TARGET_DIR 'release\MiniXS.exe') $Exe
& $Exe get-d3d12
Get-FileHash $Exe, (Join-Path $ArmDir 'D3D12\D3D12Core.dll') -Algorithm SHA256
git rev-parse HEAD
```

Record the full commit, executable and runtime DLL hashes, Rust/DXC versions, Windows SDK, MSVC and driver versions. The common version stamp keeps local tag discovery from changing one arm's build metadata. The upstream `get-d3d12` command stages Agility SDK 1.620.2 beside each executable. Verify the SDK hash matches between arms. Keep both staged images under the same filename. Supply equivalent optional DLLs only if the selected quality configuration uses them. For GPU debugging, Windows Graphics Tools and matching SDK layers are needed. Build a separate `cargo build --profile tracy --locked --bin MiniXS --features tracy` image only for diagnosis. Use plain release binaries for the FPS comparisons. [SDK installer](../../apps/larp/src/deps.rs) · [Build profiles](../../Cargo.toml) · [Tracy integration](../../crates/larp-tracy/src/lib.rs)

## Confirm workload and quality settings

1. Record the title build and hash locally, save checkpoint, OS build, Adrenalin version, motherboard firmware, chipset driver, SAM/ReBAR and HAGS settings, monitor refresh, VRR, power plan, GPU tuning, storage device and pagefile settings. Keep them fixed through a paired set. Verify 16 logical processors and that the RX 6900 XT is the selected rendering adapter.
2. Launch from a clean PowerShell environment and record inherited `LARP_*`, `VICTORY_*`, `VKD3D_*` or driver overrides that affect the run. Use the same initial cloned settings and save state for each arm. Give each arm a separate `LARP_DATA_DIR` and each experiment a separate `LARP_CACHE_DIR` outside the repo. Keep save data and the cache in distinct directories. Use the same installation, HDR state, overlays, logging level, audio configuration and display mode. Avoid capturing secrets or personal path details in shared material.
3. Begin quality validation with the Series X profile, a fixed 2560×1440 output, frame generation off and the highest visual settings the supported build renders correctly. Verify actual render scale and internal resolution. If available, hold the render scale fixed and dynamic resolution off for comparisons. Confirm RT settings and sharpness by screenshot and log. Keep driver frame generation off. Use the widest common supported frame cap for throughput comparisons and a fixed regular-use cap for a separate pacing run. Record caps enforced by the title, runtime or driver. Use `--fps` only when intentionally configuring a cap.
4. From the staged directory and after setting the arm's cache and data paths, the same base command for both arms is `& $Exe play $TitleExe --res 2560x1440 --framegen off`. The default console profile is Series X unless saved settings override it. Confirm the selected values in the title UI and startup log. If the title fails compatibility checks, record where startup or gameplay stopped and leave the target-title benchmark series pending.
5. After selecting a sound fixed quality configuration, test runtime changes at those same settings. If quality choices need comparison, run a separate quality sweep with the same binary and tune one setting at a time. Compare results with the chosen use-case frame budget (e.g. 16.67 ms for 60 FPS) and review captured motion as well as stills.

## Capture and compare

- **Routes.** Define a 90-second dense city traversal, a 90-second steady scene with a fixed camera or repeatable pan through heavy lighting/reflections, and a 90-second fast streaming route with repeatable turns/stops. Record exact save, starting pose, time/weather, start/end landmarks, instructions for inputs, and route timing. Use the same route twice if assessing first-visit versus revisit. Report startup/menu time as a separate elapsed interval. Record a 30-minute steady/traversal loop for RAM, residency and stability. Confirm routes and length after the title is runnable.
- **Cache states.** For cold MiniXS, start each run in a new empty run-specific cache root. For warm MiniXS, seed each arm by completing the same routes and allowing a clean quit, then restore the arm's own saved warm seed before its measurement runs. Keep driver cache state recorded and consistent using a repeatable platform-supported procedure. If driver or OS file caches cannot be reset, label the run as MiniXS-cold with those states uncontrolled or warm as observed. Do not mix cache-state labels. A preload experiment needs the same existing used-pipeline seed in both arms. Record explicit preload time and the first gameplay run separately.
- **Run design.** Use the exact same baseline executable for A/A. Run at least five paired repetitions per route × quality × cache state for each candidate, counterbalancing A/B and B/A order. Alternate with equal thermal conditions and restore the same save/route state. Keep every attempt and mark route misses, focus loss and capture errors with reasons. Treat crashes and visual faults as outcome data. Never discard an inconvenient frametime sample. For modes with an intentional swapchain recreation, report the transition separately and measure the gameplay intervals before/after on their own verified chains.
- **Present data.** Pin the same Intel PresentMon Console binary for all arms, e.g. v2.3.0 with `--v1_metrics`. Get the PID of the process that actually owns the gameplay swapchain and use that PID to filter the capture. Use the same hotkey/start signal as the route begins. Leave dropped rows in the CSV and retain display tracking. Confirm a single game swapchain and capture duration. Store raw capture, parser JSON and telemetry outside Git. [PresentMon v2.3.0 CLI](https://github.com/GameTechDev/PresentMon/blob/v2.3.0/README-ConsoleApplication.md)

```powershell
# Set these to the PresentMon x64 console executable, verified PID and a fresh run path.
& $PresentMon --process_id $GamePid --v1_metrics --hotkey ALT+SHIFT+F11 `
    --timed 90 --terminate_after_timed --no_console_stats --output_file $CsvPath
py -3 .\benchmarks\rdna2\presentmon.py $CsvPath > $SummaryPath
```

When a capture contains multiple swapchains, identify the gameplay chain from the capture and pass `--swap-chain 0x...`. `--pid` can further narrow a saved CSV. The analyzer rejects ambiguous, truncated-by-duration and short captures by default (300 intervals and a 60-second Present timestamp span). Its default check does not validate the route, instrumentation, actual game build or sample count across repetitions. Runs used for performance must also have matched intended capture windows. The tool computes average FPS as interval count divided by summed interval duration, 1% low as `1000 / mean(slowest ceil(1% × N) intervals in ms)`, and p50/p95/p99/p99.9 by nearest rank. It excludes the first selected interval because it can begin before recording, retains all subsequent app-present intervals including dropped rows, and separately reports display-change cadence and drop fraction. If essential display intervals are missing, the display result is `null`. With software and driver frame generation off, the application Present cadence is the rendered-frame throughput proxy. GPU completion and actual delivered cadence are assessed separately.

- **Synchronized sensors.** Run AMD Software metrics logging or equivalent at a fixed sampling interval (e.g. 1 s) for GPU utilization, engine and memory clocks, board power, edge and junction temperatures, and VRAM use. Log CPU utilization per logical processor, total/available RAM and commit, and MiniXS working set and private bytes with Windows Performance Monitor or WPR. Record GPU local budget/usage and shared memory separately from physical VRAM size, and use GPU ETW or Radeon Memory Visualizer for residency analysis when supported. Record UTC start/stop and a trace marker or timestamp alignable with the PresentMon session. Summarize mean/peak or median/p95 as appropriate and retain raw logs. [Windows Performance Recorder](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/windows-performance-recorder) · [Radeon Memory Visualizer](https://gpuopen.com/rmv/)
- **Causal captures.** Use WPR/WPA or GPUView for CPU runnable/blocked time, storage I/O and GPU queues. Use Tracy for MiniXS zone attribution including submit, translate, PSO workers and waits. Use PIX or Radeon GPU Profiler for GPU pass timing, occupancy, wave width, register spills and stalls. Measure prewarm/compile duration, counts/hits/misses available in the logs, queued/blocked time and the alignment of spikes with compile work. Mark unavailable counters explicitly. Keep heavy profilers, debug layer, GPU validation and screenshots out of timed comparison runs. [PIX](https://devblogs.microsoft.com/pix/) · [Radeon GPU Profiler](https://gpuopen.com/rgp/) · [Tracy integration](../../crates/larp-tracy/src/lib.rs)
- **Analysis.** Report metrics per run, median per arm, and median and spread of paired deltas. For FPS use candidate minus baseline; for frame-time metrics state the sign explicitly. Compare candidate deltas with the A/A noise and keep routes and cache states separate. Increase repetitions if the direction changes between runs or the result overlaps normal variability. Run the correctness matrix before keeping a change. Check startup time, p99/p99.9, dropped presents, and maximum RAM/VRAM headroom even if average FPS improves. For follow-up candidates, compare each build to the original untouched baseline and include its parent build when needed to isolate an incremental change.
