---
name: rust-engineering
description: "Builds safe, efficient Rust applications with clear ownership, error handling, concurrency, and maintainable crate boundaries."
---

# Rust Engineering

## Practices
Use ownership and borrowing deliberately; prefer safe Rust. Design modules and crates around cohesive responsibilities. Use enums and newtypes to represent domain states and prevent invalid combinations.

## Errors
Use `Result` for recoverable failures and meaningful error types at module boundaries. Add context when propagating errors. Do not use `unwrap`/`expect` on routine runtime paths unless invariants are truly guaranteed and documented.

## Async and concurrency
Choose async only when it benefits I/O concurrency. Avoid blocking operations on async executors. Use channels, locks, and shared ownership intentionally; keep critical sections short. Define cancellation and shutdown behavior.

## Quality
Run formatter, clippy, tests, and build checks. Check target platform support and dependency features. Review unsafe blocks carefully and document their safety invariants. Profile before optimizing.
