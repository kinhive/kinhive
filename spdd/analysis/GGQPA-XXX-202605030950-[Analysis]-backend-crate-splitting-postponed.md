# Backend Crate Splitting (Postponed Analysis)

## Status

- State: Postponed
- Readiness: Not ready to start
- Priority: Low

## Conclusion

Do not split `backend-rs` into multiple crates yet.

## Why Postponed

- Single binary deployment target today.
- No immediate reuse pressure from additional binaries/libraries.
- Added crate boundaries would increase maintenance overhead during rapid iteration.

## Revisit Conditions

- A second backend binary or library consumer is introduced.
- Incremental backend compile time exceeds acceptable threshold repeatedly.
- Team ownership requires stronger compile-time boundaries.

## Future Candidate Boundaries

- `reconciler` as low-risk extractable crate.
- `ticket_policy` as low-risk extractable crate.
