---
name: software-engineering-foundations
description: "Applies sound cross-language software engineering principles to implementation, maintenance, and review."
---

# Software Engineering Foundations

## Principles
- Prefer simple, explicit designs with clear ownership and boundaries.
- Separate domain logic, application orchestration, infrastructure, and presentation where useful.
- Keep functions cohesive and interfaces small.
- Validate untrusted input at system boundaries.
- Make invalid states difficult to represent.
- Use typed models and explicit error paths where supported.
- Avoid hidden global state, unnecessary coupling, duplicated business rules, and premature abstraction.
- Design for testability without building elaborate test-only architecture.

## Implementation checklist
- Are names and abstractions meaningful?
- Are responsibilities clear?
- Are errors handled at the correct boundary?
- Are resources closed and tasks cancelled correctly?
- Are concurrency and shared state safe?
- Are time, locale, currency, and timezone assumptions explicit?
- Are configuration and secrets separated from source code?
- Are edge cases and failure paths tested?

Follow the language and framework's established conventions. Do not impose a pattern merely because it is fashionable.
