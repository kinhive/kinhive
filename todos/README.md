# TODO Workflow

Use this folder for actionable, in-progress engineering work.

## Principles

- Keep one topic per file.
- Write verifiable checklist items using markdown checkboxes.
- Group complex work into phases.
- Update checklist progress as implementation advances.
- Remove the todo file once every checklist item is complete.

## File Naming

- Preferred pattern: `<topic>-<action>.md`
- Examples:
  - `notify-integration.md`
  - `backend-memory-budget-testing.md`

## Recommended Structure

```markdown
# <Title>

## Context

- Why this work matters.
- Current constraints.

## Phase 1: <Name>

- [ ] Task with measurable output
- [ ] Task with measurable output

## Phase 2: <Name>

- [ ] Task with measurable output
- [ ] Task with measurable output

## Acceptance Criteria

- [ ] User-visible or API behavior is verified.
- [ ] Tests are updated or added where needed.
- [ ] Relevant docs are updated.
```

## Completion Rule

When all checkboxes are complete, delete the todo file instead of archiving it here.
