---
name: android-kotlin-engineering
description: "Builds native Android applications in Kotlin with lifecycle-aware architecture, permissions, camera, location, and offline data."
---

# Android Kotlin Engineering

## Architecture
Separate UI, domain, and data responsibilities at a scale appropriate to the app. Use lifecycle-aware state collection and structured coroutine scopes. Avoid retaining Activity or View references beyond their lifecycle.

## Platform behavior
Handle runtime permission denial and revocation, configuration changes, process death, background limits, storage constraints, and network transitions.

## Camera and location
Use platform-supported camera APIs such as CameraX where appropriate. Handle camera contention, interrupted capture, orientation, metadata, and storage failures. Request location at the minimum precision and frequency required; explain its use.

## Offline and sync
Persist user work locally, expose synchronization status, and make upload operations retry-safe and idempotent. Test airplane mode, app restart, expired credentials, and partial uploads.

## Quality
Test on emulators and physical devices when possible, across relevant API levels and screen sizes. Do not claim device verification when only emulator tests were run.
