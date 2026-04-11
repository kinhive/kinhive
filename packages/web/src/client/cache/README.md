# API Cache Strategy

## Query Key Registry

Query keys are centralized in queryKeys.ts and grouped by domain:

- node info: ["node", "info"]
- shares list/detail/peers/sync-progress
- mounts list
- activity list
- tickets issued/joined
- peers list

All cache operations must use queryKeys.ts instead of inline arrays.

## Mutation Policies

Policies live in mutationPolicies.ts and define:

- optimistic patch behavior
- rollback behavior on request failure
- invalidation fan-out for related resources
- metadata hints for optional automation

Manual policy overrides are intentionally retained for high-risk side effects such as share join/remove and peer revoke.

## Auto-Derived vs Manual Boundaries

Auto-derived:

- operation input/output typing from OpenAPI generated declarations
- baseline invalidation hints exposed via metadata

Manual:

- optimistic update payload shaping
- rollback ordering
- cross-resource fan-out for domain-specific side effects
