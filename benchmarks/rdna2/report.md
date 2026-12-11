# Benchmark reports

| Report | Revision or comparison | Status | Evidence |
| --- | --- | --- | --- |
| B00 upstream baseline | `bd01c3c1bf38f01c8ee3ce5c5198c5e37013c1b9` | Source pinned and clean. Stock Windows release verified. Target preflight and capture pending. | Release tag, successful upstream Windows build and verified executable checksum. Target-title compatibility remains unverified. |
| W00 known-good control | `64810c9` (`rdna2-known-good-64810c9`) | Windows x64 gameplay verified by the tester. | 29.9 average FPS, 18.7 FPS 1% low, 32.83 ms average GPU busy. See [settings and telemetry](experiment-01.md). |
| A00 measurement noise | Identical W00 executable in both arms | Pending matched captures. | No repeated A/A captures. |
| [E01](experiment-01.md) | Shadow material vector read against W00 | Offline shader checks passed. Target A/B pending. | Fewer static DXIL raw buffer load instructions in all five affected shaders. |

The available executor is Linux x86-64 with no exposed GPU. The working-control metrics came from the tester’s Windows machine. Paired capture data and visual checks for the candidate are pending.

## Preparation checks

- Untouched baseline on Linux with Rust 1.98.1. `cargo test --locked -p larp-core -p larp-formats -p larp-pe -p larp-pipeline -p larp-tracy -p xtask` passed 90 tests with six upstream skips. Full workspace tests hit Windows-only dependencies on Linux. Isolated attempts also reached a Windows-only dependency declaration in `larp-game` and Windows API linkage in `larp-shader`.
- Experimental branch. The analysis tool passed six unit tests, and a selected chain from the public PresentMon 2.3.0 legacy fixture parsed successfully. The fixture confirms header and CSV compatibility. Run thresholds were lowered solely for this short fixture. [PresentMon fixture](https://github.com/GameTechDev/PresentMon/blob/v2.3.0/Tests/Gold/test_case_0_v1.csv)
- The upstream shader build script compiled 86 replacement shaders with Microsoft DXC 1.10.2611 on Linux. Each resulting file had DXBC container magic. Windows shader execution, validation layer checks and GPU rendering remain untested.
- The repository's `cargo xtask policy` passed with the benchmark package. The benchmark documents use generic title terminology to meet the source tree's checked-in content policy. These preparation checks covered the benchmark package and the original shader set.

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
