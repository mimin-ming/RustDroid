---
name: release-readiness-and-operations
description: "Prepares applications for dependable operation through observability, backups, incident response, and release checks."
---

# Release Readiness and Operations

## Before release
Verify build provenance, version, configuration, migrations, permissions, signing, dependency status, tests, and release notes. Confirm that secrets are not packaged into client applications.

## Observability
Use structured logs, useful error identifiers, health checks, and metrics for critical workflows. Avoid logging credentials or unnecessary personal data. Make failures diagnosable without exposing internals.

## Recovery
Document backup scope, retention, restore steps, recovery objectives where known, and who may execute recovery. Test restores, not only backup creation.

## Incident response
Record impact, timeline, detection, mitigation, root cause, and follow-up actions. Preserve evidence and avoid speculative blame. Define rollback and escalation procedures before high-risk releases.
