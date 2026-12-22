---
name: multi-agent-orchestration-no-mcp-acp
description: "Coordinates multiple local coding agents through shared files, CLI processes, or a local server without MCP or ACP."
---

# Multi-Agent Orchestration (No MCP / No ACP)

## Constraint
Do not require MCP or ACP. Use only mechanisms available in the local environment: shared workspace files, command-line processes, standard input/output, a local task queue, or an optional local HTTP/WebSocket service.

## Roles
A lead/supervisor agent owns requirements, task decomposition, integration, and final verification. Specialist agents receive bounded tasks such as research, implementation, testing, or review. No agent may assume another agent's work is complete without inspecting its output.

## Task contract
Every delegated task must specify:
- task ID and objective
- context and relevant files
- explicit scope and prohibited changes
- expected output/deliverables
- acceptance criteria
- dependencies and deadline/timeout
- how to report status and blockers

## Coordination options
1. **Shared files:** write task descriptions and results as structured JSON/Markdown in a dedicated directory.
2. **CLI bridge:** launch agent CLIs as child processes and capture stdout/stderr/exit codes.
3. **Local server:** optionally use a local-only FastAPI/WebSocket service with SQLite for task state and message history.
Do not expose a local coordination server to the public network by default. Bind to loopback, authenticate local clients if appropriate, and validate message size and schema.

## Concurrency and safety
Assign file ownership or disjoint file scopes. Use locks or leases for shared resources. Never let two agents edit the same files concurrently unless they coordinate through an explicit patch/review process. Agents must not overwrite each other's work. Preserve task logs and provenance.

## Integration
The lead agent reviews diffs, resolves conflicts, runs tests, and checks acceptance criteria. A second agent's claim is not verification. Keep human approval for destructive operations, credentials, production deployment, and irreversible data changes.

## No fake autonomy
Do not claim background work is continuing after the process exits. Do not assume an agent is available, connected, or authorized unless the runtime confirms it.
