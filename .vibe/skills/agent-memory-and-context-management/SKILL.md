---
name: agent-memory-and-context-management
description: "Maintains useful project context, decisions, and progress while avoiding stale assumptions and sensitive data leakage."
---

# Agent Memory and Context Management

## Store durable context
Keep project facts that materially reduce repeated discovery: architecture, verified commands, conventions, important decisions, constraints, known defects, and current milestones.

## Context record structure
Include date, project/repository identifier, fact or decision, evidence/source, confidence, affected components, and whether it may be stale. Separate user requirements from agent assumptions.

## Freshness
Re-check context against current files before relying on it. Treat remembered file paths, versions, test results, and project status as potentially stale. Update or mark obsolete after significant changes.

## Privacy and safety
Do not store passwords, tokens, private keys, personal records, or unnecessary sensitive information. Do not place secrets in prompts, shared task files, logs, or agent memory.

## Handoff
A handoff should state current objective, completed work, changed files, tests run and results, blockers, next steps, and uncommitted changes.
