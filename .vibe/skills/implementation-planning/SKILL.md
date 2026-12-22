---
name: implementation-planning
description: "Creates dependency-aware implementation plans with milestones, file-level impact, risks, and verification steps."
---

# Implementation Planning

## Planning rules
- Inspect the code before naming files or prescribing edits.
- Divide work into small, independently verifiable milestones.
- Order tasks by dependency, not by visual convenience.
- Include data migrations, compatibility, security, observability, packaging, and rollback where relevant.
- Identify which existing behavior must remain unchanged.
- Distinguish required work from optional enhancements.

## Plan format
For each task include:
1. Outcome
2. Likely modules/files (mark as provisional until inspected)
3. Dependencies
4. Implementation approach
5. Risks and mitigations
6. Tests and acceptance criteria

## Execution
After each milestone, run the narrowest useful tests. Update the plan when repository evidence changes the approach. Do not keep following a plan that has become incorrect.
