---
name: api-and-integration-engineering
description: "Builds reliable APIs and integrations with explicit contracts, validation, versioning, and failure handling."
---

# API and Integration Engineering

## Contract design
Define resources, methods, schemas, authentication, authorization, status codes, pagination, filtering, sorting, idempotency, and error formats. Prefer consistent, documented contracts.

## Reliability
- Set connection and request timeouts.
- Retry only transient failures, with bounded exponential backoff and jitter.
- Use idempotency keys or deduplication for retryable writes.
- Handle rate limits and provider outages.
- Validate and normalize external data.
- Avoid logging credentials, tokens, or sensitive payloads.
- Verify webhook signatures and defend against replay where applicable.

## Compatibility
Version intentionally. Document breaking changes and deprecation windows. Add contract tests and integration tests using mocks or provider sandboxes. Never assume undocumented third-party behavior is stable.
