# User Story 34: Distributed Tracing and Span Instrumentation

## Status

- State: Draft
- Readiness: Needs design - tracing crate in place, OTel export layer to add
- Priority: Medium (observability infrastructure)
- Depends on: Story 31 (structured logging migration) ✅

## Story

As a developer and operator,
I want all significant backend operations instrumented with tracing spans,
so that I can measure operation durations, trace request lifecycles end-to-end, and debug complex multi-step flows (join pipeline, sync, reconciliation) with timing data.

## Problem

The backend now uses `tracing` for structured logging (Story 31), but only emits log events - no spans. This means:

- No duration measurements for operations (how long does a join take? a sync cycle? a full scan?)
- No parent-child causality (which sync triggered which file writes?)
- No way to export traces to Jaeger/Grafana/OTLP collector for visualization
- Debugging complex flows (create invite -> redeem -> claim entitlement -> sync) requires correlating timestamps manually

## Design

### Phase 1: Span instrumentation (tracing only)

Add `#[tracing::instrument]` to key functions and manual spans for async workflows:

| Module                       | Spans to add                                                                             |
| ---------------------------- | ---------------------------------------------------------------------------------------- |
| `handlers/*`                 | One span per HTTP handler (method, path, status)                                         |
| `services/share_service`     | `create_share`, `remove_share`, `generate_ticket`                                        |
| `services/peer_service`      | `enforce_auth`, `revoke_peer`, `expire_entitlements`                                     |
| `handlers/join_pipeline`     | `join_share` (top-level), `import_ticket`, `start_sync`, `claim_entitlement` (sub-spans) |
| `protocol/entitlement_claim` | `handle_claim` with peer_id, entitlement_id fields                                       |
| `fs/watcher`                 | `full_scan`, `incremental_scan`, `ingest_file` with doc_id, path fields                  |
| `reconciler`                 | `reconcile` with doc_id, local_count, remote_count fields                                |
| `sync/*`                     | `sync_cycle`, `download_file` with share_id                                              |

Use `#[tracing::instrument(skip(state), fields(...))]` for handlers to avoid logging large state objects.

### Phase 2: OTLP export layer

Add OpenTelemetry export so spans can be collected:

```
tracing spans -> tracing-opentelemetry layer -> opentelemetry-otlp -> OTel Collector
```

Crates to add:

- `opentelemetry = { version = "0.x", features = ["trace"] }`
- `opentelemetry-otlp = "0.x"`
- `opentelemetry-sdk = { version = "0.x", features = ["rt-tokio"] }`
- `tracing-opentelemetry = "0.x"`

Configuration via env vars:

- `OTEL_EXPORTER_OTLP_ENDPOINT` - collector endpoint (default: disabled)
- `OTEL_SERVICE_NAME` - service name (default: crate name)
- When no endpoint is configured, only the fmt subscriber runs (zero overhead)

### Phase 3: Metrics (future)

Separate from tracing spans. Use `opentelemetry` metrics API or `metrics` crate:

- Request count/duration histograms
- Active sync count gauge
- File operations counter
- Peer connection gauge

## Acceptance Criteria

### Phase 1 (spans only - no new dependencies)

- [ ] Key handlers instrumented with `#[tracing::instrument]`
- [ ] Join pipeline has nested spans showing sub-operation timing
- [ ] Watcher scan/ingest operations have spans with doc_id
- [ ] Span durations visible in log output (tracing-subscriber fmt layer shows span enter/exit)
- [ ] No performance regression: instrument with `skip` for large args

### Phase 2 (OTLP export)

- [ ] OTLP exporter configurable via env vars
- [ ] When disabled, zero runtime overhead (no allocations, no network)
- [ ] docker-compose includes optional Jaeger service for local dev
- [ ] README documents how to enable and view traces

### Phase 3 (metrics - separate story if needed)

- [ ] Request duration histograms
- [ ] Active operation gauges

## Out of Scope

- Frontend/browser tracing (separate concern)
- Automatic alerting rules
- Production collector infrastructure (deployment-specific)

## Technical Notes

- `#[tracing::instrument]` is zero-cost when no subscriber collects spans
- `tracing-opentelemetry` bridges tracing spans to OTel spans transparently
- Span fields become OTel span attributes - structured fields from Story 31 carry over
- The `tracing::info_span!("operation", field = value)` pattern works with both fmt and OTel layers
- Consider `tracing::Span::current()` for adding fields to spans mid-flight
- For async functions, `#[tracing::instrument]` handles `.instrument()` automatically
