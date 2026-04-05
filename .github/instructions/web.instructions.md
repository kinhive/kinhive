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

## Semantic HTML and Accessibility

- Prefer semantic elements over generic containers when structure has meaning:
	- Use `header`, `main`, `section`, `nav`, `aside`, `footer` for page regions.
	- Use `form`, `fieldset`, and `legend` for grouped form controls.
	- Use `ul`/`ol` + `li` for lists of items (tickets, events, shares), not repeated generic blocks.
	- Use `article` for independently meaningful feed/list entries when appropriate.
- Use `button` for actions and `a` for navigation; do not emulate clicks with non-interactive tags.
- Keep heading hierarchy meaningful (`h1` to `h6`) and avoid skipping levels without reason.
- Associate labels with controls (`label` + input/textarea/select), and keep accessible names explicit.
- For modal/dialog UIs:
	- Use semantic dialog patterns (`dialog` where supported) or `role="dialog"` + `aria-modal="true"`.
	- Ensure focus is moved into the dialog on open and restored to trigger on close.
	- Provide Escape-to-close behavior unless there is a strong reason not to.
- Treat semantics as a first-class requirement in reviews; avoid "div for everything" unless there is no semantic alternative.

## References

- Root guidelines: .github/copilot-instructions.md
- Canonical formatting/linting policy: .github/instructions/agent-formatting.md
- Quick start and commands: README.md
- Project structure and conventions: docs/05-project-structure-and-guidelines.md
- OpenAPI discovery workflow: docs/06-openapi-frontend-discovery.md
