---
name: architecture-and-system-design
description: "Designs maintainable application architectures, module boundaries, APIs, and system-level trade-offs."
---

# Architecture and System Design

## Design process
1. Capture functional and quality requirements: reliability, latency, scale, privacy, offline use, maintainability, and cost.
2. Identify system boundaries, actors, trust zones, data ownership, and external dependencies.
3. Choose the simplest architecture that meets current requirements and has a credible growth path.
4. Define module responsibilities and dependency direction.
5. Define API contracts, data models, error semantics, and versioning.
6. Consider failure modes: unavailable dependencies, retries, duplicate requests, partial writes, and recovery.
7. Document important decisions and alternatives.

## Trade-offs
Evaluate modular monoliths before microservices unless independent deployment, scaling, ownership, or fault isolation justifies distributed complexity. Use asynchronous messaging only when decoupling or buffering provides measurable value. Do not introduce caches, queues, service meshes, or event sourcing by default.

## Required outputs for major designs
- component/context diagram (text or Mermaid is acceptable)
- key data flows
- API and persistence boundaries
- security and failure considerations
- deployment topology
- migration and rollback approach
- explicit trade-offs and unresolved assumptions
