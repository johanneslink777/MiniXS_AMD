# Benchmark reports

| Report | Revision or comparison | Status | Evidence |
| --- | --- | --- | --- |
| B00 upstream baseline | `bd01c3c1bf38f01c8ee3ce5c5198c5e37013c1b9` | Source pinned and stock Windows release verified. The tester reported correct rendering. Matched performance reference pending. | Official `v2.1.2` and known-good fork build are available for comparison. |
| A00 measurement noise | Identical B00 executable in both arms | Pending matching A/A capture. | No A/A measurements. |
| Control and E01 | `64810c9` / `789f399` | 28.5 versus 27.2 average FPS, with unequal workloads. | Control GPU busy was 34.62 ms. E01 submitted 8.9% more draws. |
| E02 and E03 | `d851b6a` | Tester saw no noticeable FPS improvement in either mode. | Target observations. |
| Renderer Performance | `8abbabf` | Rejected for visual regressions with little perceived FPS change. Source rollback restores upstream reflections and DXR pool layout. | 27.9 median FPS over 27 selected log windows. Peak local usage 10,200 MiB. [Runtime audit and capture steps](renderer-audit.md) |

The Linux executor cannot measure RX 6900 XT gameplay. The target observations above come from the tester or the supplied session logs. Use the full-quality `d64bdf8` diagnostic artifact to identify the dominant timed passes before starting another rendering change.

## Preparation checks

- Untouched baseline on Linux with Rust 1.98.1. `cargo test --locked -p larp-core -p larp-formats -p larp-pe -p larp-pipeline -p larp-tracy -p xtask` passed 90 tests with six upstream skips. Full workspace tests hit Windows-only dependencies on Linux. Isolated attempts also reached a Windows-only dependency declaration in `larp-game` and Windows API linkage in `larp-shader`.
- Experimental branch. The analysis tool passed six unit tests, and a selected chain from the public PresentMon 2.3.0 legacy fixture parsed successfully. The fixture confirms header and CSV compatibility. Run thresholds were lowered solely for this short fixture. [PresentMon fixture](https://github.com/GameTechDev/PresentMon/blob/v2.3.0/Tests/Gold/test_case_0_v1.csv)
- The upstream shader build script compiled 86 replacement shaders with Microsoft DXC 1.10.2611 on Linux. Each resulting file had DXBC container magic. Windows shader execution, validation layer checks and GPU rendering remain untested.
- The repository's `cargo xtask policy` passed with the benchmark package. The benchmark documents use generic title terminology to meet the source tree's checked-in content policy. No runtime source, shaders, defaults or dependencies changed.

## Per-build report form

Copy this section into the run evidence directory once for B00 and once for each candidate. Include supporting reports for each scene and cache state. Use `unavailable` for telemetry that could not be collected and identify the missing source.

| Field | Value |
| --- | --- |
| Report ID / hypothesis | |
| Upstream SHA / candidate SHA / executable SHA-256 | |
| Change, exact one-variable test, default and overrides | |
| Title build/hash and route ID, checkpoint, weather, inputs and timing | |
| OS, GPU driver, firmware, adapter/PCI ID, ReBAR, HAGS, CPU and RAM | |
| Rust, MSVC, SDK, DXC, Agility version and build flags | |
| Output and internal resolution, quality/RT settings, HDR, cap, display/VRR, FG | |
| Cache condition, priming, driver/OS cache state and seed identities | |
| Capture/sensor tools and versions, sampling rate and clock alignment | |
| Correctness case IDs, screenshots/video and logs | |
| Capture failures, crashes and their reproducibility | |

Use one row per attempt with a pointer to raw PresentMon, telemetry, runtime log and parser JSON. Keep the two rows of every pair together when computing paired deltas.

| Pair/run/order | Route/cache | App-present FPS / 1% low | p50/p95/p99/p99.9 ms | Display-change FPS / 1% low / dropped % | Hitches >25 / 33⅓ / 50 / 100 ms | Evidence or run failure |
| --- | --- | --- | --- | --- | --- | --- |
| Pending | | | | | | |

| Run or aggregate | GPU utilization / graphics and memory clocks | Power / edge and hotspot °C | Local usage / DXGI budget / shared memory | Per-logical-core CPU / working set / private bytes / system commit | Startup, shader compile counts/times, PSO wait and cache state |
| --- | --- | --- | --- | --- | --- |
| Pending | | | | | |

Include the per-arm medians, difference per pair, spread, observed A/A noise, and the correctness verdict. State whether the profile supports the hypothesized mechanism and whether the effect persists across tested routes, cache states and sustained play. Link the raw evidence for any performance claim.
