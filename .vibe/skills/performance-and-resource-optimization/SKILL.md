---
name: performance-and-resource-optimization
description: "Measures and improves CPU, memory, GPU, storage, network, and startup performance without sacrificing correctness."
---

# Performance and Resource Optimization

## Method
1. Define a measurable performance target and representative workload.
2. Establish a baseline with repeatable measurements.
3. Profile before optimizing.
4. Identify the dominant bottleneck: CPU, memory, I/O, database, network, rendering, GPU, startup, or contention.
5. Change one major factor at a time.
6. Re-measure and run correctness/regression tests.

## Rules
- Avoid speculative micro-optimizations.
- Watch allocation rates, memory growth, leaks, blocking calls, thread contention, and unnecessary polling.
- Use batching, caching, streaming, and concurrency only when they improve measured outcomes.
- Bound queues, retries, caches, and background work.
- Consider low-end hardware and thermal/power constraints when relevant.

Report before/after measurements, workload, environment, and trade-offs. Never fabricate benchmark numbers.
