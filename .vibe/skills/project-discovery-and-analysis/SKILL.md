---
name: project-discovery-and-analysis
description: "Inspects unfamiliar repositories and builds an accurate map of their structure, behavior, dependencies, and risks before changes."
---

# Project Discovery and Analysis

## Goal
Build a reliable understanding of an existing project before editing it.

## Workflow
1. Identify repository root, language(s), frameworks, package managers, build tools, runtime targets, and entry points.
2. Inspect README, contributor instructions, agent instructions, manifests, lockfiles, environment examples, CI workflows, tests, migrations, and configuration.
3. Map major modules and data flow. Trace important user workflows from UI/API entry to persistence and external services.
4. Identify architecture style, naming conventions, error-handling patterns, state management, dependency boundaries, and test strategy.
5. Inspect Git status and recent history. Do not overwrite uncommitted user changes.
6. Run safe baseline commands: format check, lint, tests, build, or static analysis as appropriate. Do not run destructive setup scripts.
7. Record discovered facts separately from assumptions and unknowns.

## Deliverable
Produce a concise project map:
- purpose and supported platforms
- setup/build/run commands verified from repository evidence
- entry points and important modules
- data stores and external integrations
- test coverage and current baseline
- architectural constraints
- risks, missing documentation, and recommended next steps

Do not make speculative claims. If a command cannot be run due to missing tools, state that explicitly.
