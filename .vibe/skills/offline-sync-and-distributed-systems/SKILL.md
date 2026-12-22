---
name: offline-sync-and-distributed-systems
description: "Builds resilient synchronization and distributed workflows that tolerate retries, partial failures, and concurrent updates."
---

# Offline Sync and Distributed Systems

## Model the workflow
Define entities, authoritative owners, versioning, operation identity, ordering requirements, conflict rules, and deletion/tombstone behavior.

## Delivery semantics
Assume messages and requests may be duplicated, delayed, reordered, or lost. Design idempotent handlers, deduplication, bounded retries, dead-letter handling, and observability. Do not claim exactly-once delivery unless the full system provides it.

## Conflict handling
Choose per-entity or per-field policies deliberately: server-wins, client-wins, merge, append-only, or user resolution. Last-write-wins requires trustworthy version/time assumptions and can silently discard work.

## Recovery
Support resuming interrupted sync, retrying failed items, schema evolution, and reconciliation. Track pending, in-progress, succeeded, and failed states. Test duplicate, reordered, stale, and partially applied operations.
