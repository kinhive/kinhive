---
description: "Use when working on Ripple frontend files, Express proxy code, web tests, or UI behavior in packages/web. Covers reactive @ usage, server proxy constraints, and frontend test expectations."
name: "Web Guidelines"
applyTo: "packages/web/**"
---
# Web Guidelines

## Ripple Reactivity

- Always use @ for tracked values in templates and reactive reads.
- Correct example: if (@searchQuery)
- Incorrect example: if (searchQuery)

## Web Server and Proxy

- Keep proxy behavior in packages/web/src/server.mts focused on forwarding /api requests to backend.
- Respect environment-driven ports and avoid hardcoded dev/test values in source.

## Testing and E2E Interaction

- Keep frontend test updates aligned with behavior changes in UI and proxy paths.
- Preserve E2E assumptions: test orchestration is in test_search_ui.spec.ts, not Playwright webServer config.
- Avoid introducing changes that mix dev and test ports.

## Style and Tooling

- Follow Biome formatting/linting for supported files.
- .ripple files are not Biome-formatted; keep style consistent with nearby TypeScript and existing ripple files.

## References

- Root guidelines: .github/copilot-instructions.md
- Canonical formatting/linting policy: .github/instructions/agent-formatting.md
- Quick start and commands: README.md
- Project structure and conventions: docs/05-project-structure-and-guidelines.md
- OpenAPI discovery workflow: docs/06-openapi-frontend-discovery.md
