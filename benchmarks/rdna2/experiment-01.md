# E01 — One vector read for ray-traced shadow material data

## Known-good control

The RX 6900 XT 16 GB system with a Ryzen 7 5700X3D and 32 GB RAM ran `64810c9` correctly after dependency, pagefile, and graphics-setting changes. The earlier black-world cause remains unconfirmed. Keep the working install, including its runtime DLLs and launcher preset. The tag `rdna2-known-good-64810c9` points to the exact source used in the control executable. [Rollback tag](https://github.com/johanneslink777/MiniXS_AMD/tree/rdna2-known-good-64810c9) · [Control artifact](https://github.com/johanneslink777/MiniXS_AMD/actions/runs/48812907319/artifacts/16537863019)

| Reported configuration | Value |
| --- | --- |
| Console profile and resolution | Series X, 1080p internal to 1440p output |
| Upscaler, RT and frame generation | FSR Quality, hardware RT on, frame generation off |
| Frame cap | Uncapped |
| Average / 1% low / maximum FPS | 29.9 / 18.7 / 41 |
| Average frame time / GPU busy / CPU submit | 33.39 / 32.83 / 0.47 ms |
| VRAM and draws | 10.2 GB, 7,902 draws per frame on average |
| Stability on the reported run | Zero crashes or memory errors |

GPU busy is about 98% of the reported frame interval. That and the short CPU submit time put GPU work first for profiling. The report does not break down shader execution, ray traversal, AS builds, or queue stalls. Draw count and VRAM use describe the workload without attributing time to either.

## Candidate

E01 changes one read in the alpha-tested candidate path of the five shared shadow-ray replacement shaders. The candidate reads the four consecutive dwords of a material record with `ByteAddressBuffer.Load4`. The clamped, dword-aligned base and the raw view's existing shift make this the same four addresses as the scalar reads. Each dword keeps its original bit pattern. Ray traversal, sample count, texture LOD arithmetic, alpha tests, and barriers follow the existing code. The change ships on the experimental branch as part of the compiled shader and applies on any adapter that runs those replacements. [Shader source](../../shaders/replace/trace_shadow_rays.hlsli) · [Direct3D raw loads](https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/ld-raw--sm5---asm-)

The Linux DXC 1.10.2611 preflight compiled and validated the original and modified SM 6.6 shaders. These counts describe static DXIL raw buffer load instructions across each shader. The RX 6900 XT driver decides how to lower them, and actual execution frequency depends on the scene.

| Replacement | Control | E01 |
| --- | ---: | ---: |
| `07c93bfb77fecebb` | 366 | 360 |
| `96ccb14ef981fd85` | 552 | 546 |
| `0e64f14fae060d04` | 448 | 442 |
| `002e93a6cc2aa355` | 387 | 381 |
| `dbdbf36298727135` | 645 | 633 |

## Target verification

1. Stage the two executables against the same known-good runtime DLLs and launcher preset. Use **Local Exe** to select each `MiniXS.exe`. Confirm the log shows the intended build, 2560×1440 output, actual internal size, FSR provider, hardware RT, and frame generation off. Preserve the working pagefile configuration. Use isolated MiniXS caches and warm both arms with the same route. Each experimental shader produces a different shader/PSO identity, so log cold and warm runs separately.
2. Compare the same camera and save in a scene with visible artificial or sun shadows and alpha-tested objects such as foliage or fences. Check first arrival, then settled stills and moving shadow edges. Look for misplaced, missing, or shimmering shadows and black or incomplete world rendering. Apply [C01–C06](correctness.md) and stop scoring if correctness regresses.
3. For throughput, capture the same uncapped route in five counterbalanced pairs with GPU counters and frame-time telemetry as in the [benchmark protocol](README.md). Record the candidate and control results in the [report form](report.md). Collect average FPS, 1% low, p99, GPU busy, clocks, power, and VRAM. Keep recording options identical.
4. For diagnosis, run the same route separately in each build with `LARP_CARD_TIMES=1` in the Launcher environment. Save the MiniXS log and look for the shader IDs above, the layer's ray-tracing structure builds and position copies, the FSR pass, and waits for other queues. The sums can overlap across queues and include nearby barriers. Use Radeon GPU Profiler for per-event duration, wave occupancy, VGPR usage, and VMEM/barrier stalls if the aggregates leave the cause unclear. [MiniXS GPU timing](../../crates/larp-gpu/src/cardzones.rs) · [Radeon GPU Profiler](https://gpuopen.com/rgp/)

If the changed shadow passes are absent or represent a small fraction of GPU time on the route, retain the result and use the measured top passes to choose the next experiment. Separate BLAS/TLAS build and position-copy cost from ray-query traversal. Change barrier scope only with a trace that shows a relevant stall and evidence that the resource dependencies are preserved. Compare Wave32/Wave64 only within an identified hot shader after checking lane semantics, occupancy and spills.

**Status.** The control metrics above are user-reported. E01 target timings, visual comparison and soak testing are pending.
