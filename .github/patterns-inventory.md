# Patterns Inventory

Living, open-ended list of implementation patterns observed in this codebase.

Back to project overview: [README.md](../README.md).

## Scope

- Do not limit entries to any predefined taxonomy.
- Record any recurring implementation pattern that is materially present in code.
- Pattern names are examples, not an exhaustive or exclusive set.

## Found Examples

- Builder: Rust request/endpoint builder flows.
- Proxy: web server forwards /api calls to backend.
- Adapter: notify adapter wraps filesystem notify semantics.
- Fallback Strategy: notify watcher falls back to polling.
- Observer/Watcher: filesystem watcher manager and polling-based listeners.
- Optimistic Update: web mutation policies update cache before server confirmation.
- Cache-aside: fetchCached + query invalidation policies.
- Auto-Regen Hooks: pre-commit hooks auto-regenerate derived files (OpenAPI spec, requirements dashboard).

## Maintenance

- Add newly discovered patterns as features evolve.
- Remove items if no longer represented in code.
- Keep this list flexible: new categories can be introduced only when useful for understanding, not as a fixed checklist.
