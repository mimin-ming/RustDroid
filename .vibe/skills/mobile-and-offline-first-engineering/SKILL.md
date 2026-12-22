---
name: mobile-and-offline-first-engineering
description: "Designs mobile applications with lifecycle safety, device permissions, offline storage, synchronization, and resilient user experiences."
---

# Mobile and Offline-First Engineering

## Mobile foundations
Respect app lifecycle, background execution limits, permission rationale, secure local storage, battery, network variability, and platform UI conventions. Request only permissions needed for a clear feature.

## Offline data
Define local source of truth, pending operations, sync states, conflict policy, retry behavior, and deletion semantics. Use stable client-generated identifiers and idempotent server operations to prevent duplicates.

## Synchronization
Handle intermittent connectivity, expired authentication, partial failures, clock skew, duplicate delivery, and schema changes. Never assume device time or GPS is perfectly accurate. Preserve unsynced user work and surface sync status.

## Device features
For camera, location, files, and notifications, handle permission denial, revoked permissions, unavailable hardware, low storage, and background restrictions. Minimize collection and retention of sensitive location/media data.
