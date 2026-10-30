# User Story 109: Watcher Ignore Patterns: Delete the Spec or Implement

## Status

State: Blocked
Readiness: Blocked on the owner's pick (variant 1/2/3). Found by the Night 3 conformance audit (F-14); the spec section is marked Not implemented meanwhile.

## Story

As the owner, I want the watcher's ignore behavior to match its spec, so that nobody relies on an exclusion that does not exist.

## Problem

`specs/watcher-behavior.md` § Ignore Patterns promises `.DS_Store` / `Thumbs.db` exclusion, a configurable hidden-file rule, and per-Space configuration. None of it exists in `packages/backend/src`; only the reserved local-only temp names (DOC-KEY-012) are skipped.

## Design

| Variant         | Behavior                                                                       | Fits "share anything the OS allows" | Cost                                                 |
| --------------- | ------------------------------------------------------------------------------ | ----------------------------------- | ---------------------------------------------------- |
| 1 (recommended) | Delete the section; everything syncs (today's truth)                           | yes                                 | docs only                                            |
| 2               | Built-in junk list (`.DS_Store`, `Thumbs.db`, `desktop.ini`), not configurable | mostly                              | small code + tests                                   |
| 3               | Per-share `.kinhiveignore` (gitignore syntax)                               | yes (opt-in)                        | medium: parser, watcher + scan + mirror paths, tests |

```mermaid
flowchart LR
  FS[filesystem event] --> V1{variant}
  V1 -->|1| S[sync every file]
  V1 -->|2| J{junk name?} -->|no| S
  J -->|yes| X[skip]
  V1 -->|3| I{matches .kinhiveignore?} -->|no| S
  I -->|yes| X
```

### Open Questions

1. Which variant: 1, 2 or 3?

## Acceptance Criteria

- [ ] The spec matches the code for the chosen variant, with an ID bound to a test (variants 2/3) or the section deleted (variant 1).
