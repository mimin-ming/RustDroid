# Benchmarking

Status: M1. No performance benchmarks or performance claims exist yet.

M1 contains no VM runtime, rendering path, guest storage, or network data path,
so there is nothing meaningful to benchmark. The `diagnostics` command is a
correctness tool, not a benchmark.

## Rules for later measurements

1. Profile before optimizing. Record the bottleneck before changing code.
2. Measure before and after on the same host, workload, and configuration.
3. Record CPU model, OS, kernel, memory, QEMU version, Android image, device
   profile, backend, and display resolution.
4. Run enough repetitions to report variation, not a single best run.
5. Do not claim a speedup without a measured baseline and a repeatable result.
6. Do not trade correctness or stability for a small gain without recording the
   tradeoff.

## Planned benchmark areas

| Area | Milestone | Candidate measurements |
| --- | --- | --- |
| Core CLI startup | M12 | Wall-clock process start to diagnostics output; small regression guard only. |
| VM startup | M5, M12 | Time from start command to confirmed running state, and to Android boot completion. |
| CPU virtualization | M3, M12 | Guest workload throughput versus a documented reference; host CPU time. |
| Host memory | M12 | Resident memory of RustDroid processes and QEMU under idle and active workloads. |
| Graphics | M6, M12 | Frame interval distribution, dropped frames, host CPU and GPU use, frame copies. |
| Disk I/O | M5, M12 | Sequential and random throughput, latency, and snapshot or clone time. |
| Resource scheduling | M12 | Multi-VM CPU and memory behavior under controlled load. |

Criterion is the preferred Rust benchmarking library for microbenchmarks.
End-to-end timing uses the real application and real QEMU process. Benchmarks
that need hardware acceleration must state whether they ran on real hardware;
otherwise they are skipped, not reported as results.

## Reporting

Store raw results and the exact command used with each report. Summarize median
and spread, and list the host and versions. Negative results and regressions
must be reported too.
