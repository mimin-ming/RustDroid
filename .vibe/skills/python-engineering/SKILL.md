---
name: python-engineering
description: "Develops maintainable Python applications, automation, services, packaging, and tests using modern Python practices."
---

# Python Engineering

## Practices
Use supported Python versions and project-specific tooling. Prefer virtual environments and reproducible dependency management. Add type hints to public interfaces and complex logic. Use dataclasses or validation models where useful.

## Reliability
Use context managers for resources, explicit timeouts for I/O, structured logging, and clear exception boundaries. Avoid broad exception swallowing and unsafe `eval`/deserialization. Use pathlib for paths and handle Windows path/encoding differences.

## Concurrency
Choose asyncio, threads, or processes based on workload and library support. Avoid blocking the event loop. Protect shared state and ensure workers can shut down cleanly.

## Quality
Add pytest tests, lint/format/type checks as appropriate. Keep UI code separate from business logic. Package applications with verified dependency versions and document installation/build commands.
