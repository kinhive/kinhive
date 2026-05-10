# Analysis — Self-Hosted Agentic Project Management

| Field  | Value                                                                          |
| ------ | ------------------------------------------------------------------------------ |
| ID     | GGQPA-XXX-202605101330-[Analysis]-self-hosted-agentic-project-management       |
| Story  | Self-hosted AI-first project management for SPDD and requirements backlog work |
| Status | Analysis                                                                       |
| Author | Sisyphus                                                                       |

---

## Decision

Prefer a free, self-hosted stack built around **Kandev** as the operator-facing control plane and **Ralphai** as the first execution harness for issue, PRD, and local-plan driven work.

Keep **Kelos** as the infrastructure-grade option if backlog execution needs Kubernetes-native scheduling, declarative agent definitions, or event triggers from GitHub, Linear, Jira, webhooks, or cron. Keep **OpenHands** as the best open-source runtime or SDK foundation if the project later needs a custom execution backend rather than an off-the-shelf board.

Do not select hosted-only paid platforms as the primary path. GitHub Copilot cloud agent and Devin are useful reference points, but they do not satisfy the self-hosted and free platform requirement.

## Requirement Summary

The target workflow is not another local coding assistant. The desired system should let the operator:

- Define agent profiles and the containers or workspaces they run in.
- Assign independent agents to SPDD, requirements, or backlog items.
- Run multiple agents in parallel without workspace conflicts.
- See live progress, logs, diffs, branches, and PRs.
- Provide feedback while preserving a review-first workflow.
- Use current OpenAI and GitHub Copilot subscriptions, while leaving room for additional providers later.

For this analysis, **free and self-hosted** means the orchestration platform can be run locally or on owned infrastructure without a required SaaS subscription. It does not mean model usage is free. OpenAI API usage, GitHub Copilot subscription costs, GitHub Actions minutes, cloud VMs, Kubernetes nodes, and future model-provider costs remain separate operating costs.

## Local Workflow Fit

This repository already has durable planning artifacts that map well to agentic backlog execution:

- `requirements/README.md` is the generated requirements dashboard.
- `requirements/[User-story-*].md` files are the business-level backlog items.
- `spdd/analysis/*.md` files preserve strategic context.
- `spdd/prompt/*.md` files preserve REASONS Canvas and implementation prompts.
- `docs/spdd-workflow-reference.md` defines artifact naming and lifecycle rules.
- `opencode.jsonc` already defines OpenCode permissions, LSP servers, and Playwright MCP integration.

The agent-management tool should therefore treat markdown requirements and SPDD artifacts as source inputs, and produce reviewable branches or PRs as outputs. Direct autonomous merges should be out of scope until the project has enough confidence in the agent loop.

## Evaluation Criteria

| Criterion                 | Meaning                                                                              |
| ------------------------- | ------------------------------------------------------------------------------------ |
| Self-hosted/free platform | Can run without mandatory hosted subscription for the platform itself.               |
| Provider flexibility      | Can use OpenAI/Codex, GitHub Copilot, OpenCode, Gemini, Claude Code, or custom CLIs. |
| Backlog fit               | Can map tasks to requirements, GitHub issues, PRDs, local plans, or SPDD artifacts.  |
| Isolation                 | Supports git worktrees, Docker, pods, or remote sandboxes for parallel work.         |
| Progress visibility       | Shows logs, status, diffs, branches, PRs, or timelines.                              |
| Human feedback            | Supports review, comments, reruns, or iterative task refinement.                     |
| Operational weight        | Amount of infrastructure and workflow migration required.                            |
| SPDD alignment            | Encourages plan, implementation, review, and prompt-artifact traceability.           |

## Comparison

### Kandev

**Role:** Primary control-plane candidate.

Kandev is the closest match to the requested product shape: an AI Tracker and development environment for orchestrating multiple agents, reviewing changes, and opening PRs. It is self-hostable, multi-provider, and designed around parallel task execution. Its support for local processes, Docker executors, remote executor concepts, and git worktree isolation maps directly to independent backlog execution.

Strengths:

- Operator-facing Tracker and pipeline views.
- Multi-agent support across common coding-agent CLIs, including Codex, GitHub Copilot, OpenCode, Gemini, Cursor, and others.
- Integrated review surface with terminal, file tree, editor, browser preview, and git changes.
- Git worktree isolation for concurrent tasks.
- Custom workflows such as Tracker and Plan & Build, which aligns with SPDD's analysis, prompt, implementation, and review loop.

Weaknesses:

- Issue-tracker import is currently a roadmap item rather than the strongest present capability.
- It may need a bridge from `requirements/*.md` or GitHub issues into board tasks.
- As a fast-moving tool, agent integrations should be verified before committing to a large migration.

Fit: **Best first evaluation target** for the human-facing dashboard and multi-agent workbench.

### Ralphai

**Role:** Best early execution harness.

Ralphai is not a full project-management UI, but it is highly aligned with SPDD-style backlog execution. It can run against GitHub issues, PRDs, and local plans, creates isolated worktrees, drives fresh-session iterations, feeds build/test results back into the agent, detects stuck loops, and opens draft PRs.

Strengths:

- Very good issue-to-PR and PRD-to-issues workflow.
- Fresh agent sessions reduce context rot during long autonomous runs.
- Worktree isolation fits parallel backlog execution.
- Build/test feedback loops align with review-first SPDD expectations.
- Lower operational weight than a full platform.

Weaknesses:

- CLI-first rather than board-first.
- Less suitable as the single source of project-management truth.
- Requires GitHub issue discipline or local plan conventions for best results.

Fit: **Best near-term automation layer** for turning SPDD or requirements items into draft PRs.

### Kelos

**Role:** Infrastructure-grade orchestrator.

Kelos is a Kubernetes-native framework for autonomous coding agents. It defines agent tasks, workspaces, credentials, pod resources, prompts, and task spawners as version-controlled resources. This is the strongest option if the desired end state is an internal agent platform rather than a local developer tool.

Strengths:

- Declarative Tasks, Workspaces, AgentConfigs, and TaskSpawners.
- Kubernetes pods provide strong isolation and resource controls.
- Supports triggers from GitHub issues/PRs, Linear, Jira, generic webhooks, schedules, and HTTP sources.
- Supports dependency chains between tasks.
- Good fit for container-defined agents and future provider expansion.

Weaknesses:

- Requires Kubernetes operations.
- Less ergonomic than Kandev for interactive review and steering.
- Overkill if the initial goal is a single-repo personal control plane.

Fit: **Best later-stage option** if agent execution becomes infrastructure.

### OpenHands

**Role:** Runtime and SDK foundation.

OpenHands is a strong open-source autonomous software-engineering agent platform and SDK. It can run agents locally or in Docker/Kubernetes-style remote execution environments and is model-agnostic. It is more useful as an execution layer or custom platform foundation than as a project-management board by itself.

Strengths:

- Open-source and widely adopted.
- Model-agnostic, with local, CLI, GUI, SDK, and server surfaces.
- Suitable for Docker/Kubernetes execution and custom internal tooling.
- Good foundation if a custom SPDD-aware orchestrator is later built.

Weaknesses:

- Not primarily a backlog/project-management control plane.
- Requires additional workflow glue for requirements, SPDD traceability, board state, and operator review.

Fit: **Best build-your-own runtime foundation**, not the first control-plane choice.

### Wallfacer

**Role:** Secondary control-plane candidate.

Wallfacer is an autonomous engineering platform centered on chat, specs, tasks, and code. It explicitly supports per-task containers, git worktrees, live logs, traces, timelines, diff review, and usage/cost tracking.

Strengths:

- Strong conceptual fit for specs-to-tasks-to-code.
- Per-task isolation and audit visibility align with the user's requested workflow.
- Spec-centric model resembles SPDD more closely than generic issue boards.

Weaknesses:

- Newer and should be validated for maturity, installation reliability, and supported agent CLIs.
- Adoption risk is higher than Kandev or OpenHands.

Fit: **Worth evaluating second**, especially if its spec model proves compatible with SPDD artifacts.

### Multica

**Role:** Managed-agents board candidate.

Multica positions agents as teammates assigned to issues. It is self-hostable with Docker Compose and supports a broad set of coding-agent CLIs through a local daemon model.

Strengths:

- Board and progress model are close to the requested workflow.
- Self-hosting path is documented with Docker Compose.
- Supports many agent CLIs and provider expansion.

Weaknesses:

- Local daemon model may be less clean than centralized container-per-task execution.
- Needs validation against SPDD markdown and GitHub issue workflows.

Fit: **Good alternate control-plane candidate** if Kandev does not fit operationally.

### Optio

**Role:** Heavyweight platform candidate.

Optio provides repo tasks, standalone tasks, persistent agents, isolated Kubernetes pods, structured logs, costs, PR watchers, CI tracking, review-triggered resumes, and connections to services like GitHub, Slack, Linear, Jira, Notion, PostgreSQL, Sentry, and MCP servers.

Strengths:

- Strong end-to-end platform model.
- Repo tasks map well to code-producing backlog items.
- Persistent agents could support long-running project roles.

Weaknesses:

- Operationally heavier than needed for the first rollout.
- More platform surface means more security and reliability evaluation before adoption.

Fit: **Defer until Kandev/Ralphai/Kelos prove insufficient**.

### AgentsMesh

**Role:** Enterprise-leaning workforce platform.

AgentsMesh offers AgentPods, task management, PR/MR integration, self-hosted runners, multi-agent collaboration, audit logs, RBAC, and multi-tenant structure.

Strengths:

- Rich workforce and task-management concepts.
- Strong enterprise feature direction.

Weaknesses:

- Source-available and enterprise-leaning licensing may not satisfy the desired free/open path.
- Likely too heavy for the initial personal or single-repo use case.

Fit: **Monitor, but do not choose as the primary free self-hosted path**.

### Agent Swarm

**Role:** Experimental autonomous swarm.

Agent Swarm runs lead and worker coding agents in Docker containers and routes tasks from Slack, GitHub, GitLab, email, or API sources. It is interesting for autonomous coordination and shared memory.

Strengths:

- Docker worker model fits independent execution.
- Strong autonomous delegation concept.
- Useful for experimenting with lead-worker decomposition.

Weaknesses:

- Less aligned with SPDD governance and review-first backlog management.
- More swarm behavior than controlled project-management workflow.

Fit: **Experiment only after a governed control plane is in place**.

### multiclaude and Open Harness

**Role:** Harness components, not project management.

multiclaude provides tmux and git-worktree orchestration for multiple Claude Code agents. Open Harness provides Docker-based long-lived sandboxes for one project and can run agents such as Claude, Codex, OpenCode, Pi, or DeepAgents.

Strengths:

- Useful execution primitives.
- Low conceptual overhead for local experimentation.
- Worktree or container isolation can be reused in a custom stack.

Weaknesses:

- Not full backlog/project-management systems.
- Provider-specific or harness-specific constraints.

Fit: **Useful building blocks**, but not the primary system.

## Hosted Reference Points

Hosted platforms should be treated as comparison points rather than primary choices:

- **GitHub Copilot cloud agent** is highly relevant because the user already has GitHub Copilot. It supports GitHub issue assignment, background work in an ephemeral GitHub Actions environment, branch and PR creation, logs, and review feedback. It is not self-hosted, but it may be useful for simple GitHub-native issues.
- **Devin** is a strong hosted autonomous engineer for Linear/Jira/GitHub-style backlog work, but it is closed and paid. It does not satisfy the self-hosted/free requirement.

## Recommended Architecture

```mermaid
flowchart TD
    REQ[requirements/*.md] --> SPDD[SPDD analysis and prompt artifacts]
    SPDD --> ISSUE[GitHub issue or local execution plan]
    ISSUE --> BOARD[Kandev board]
    BOARD --> RUN[Ralphai or agent CLI run]
    RUN --> WT[isolated git worktree or Docker workspace]
    WT --> PR[draft PR]
    PR --> REVIEW[human review and SPDD sync]
    REVIEW --> BOARD

    BOARD -. future infra .-> KELOS[Kelos TaskSpawner]
    KELOS -. schedules pods .-> POD[Kubernetes agent pod]
    POD -. opens .-> PR
```

## Phased Adoption Plan

### Phase 1: Local Pilot

Evaluate Kandev as the board and review surface. Configure only the providers already available: OpenAI/Codex-oriented agents and GitHub Copilot-compatible workflows. Do not add new model providers during the first pilot.

Success criteria:

- Import or manually create 3 to 5 tasks from `requirements/*.md`.
- Run at least two agents in parallel in isolated worktrees or containers.
- Review diffs, logs, and terminal output without leaving the control plane.
- Confirm no task writes directly to the main branch.

### Phase 2: Execution Harness

Evaluate Ralphai against one proposed or partial requirement. Prefer a low-risk documentation or test-improvement item before trying feature work.

Success criteria:

- A requirements or SPDD item becomes a GitHub issue or local plan.
- Ralphai creates an isolated worktree and draft PR.
- Build/test output is fed back into the agent loop.
- Human review remains required before merge.

### Phase 3: SPDD Bridge

Create a thin convention or script that turns SPDD/requirements artifacts into agent-ready task prompts.

The generated task should include:

- Requirement file path.
- Related SPDD analysis and prompt artifacts.
- Acceptance criteria.
- Required test/build commands.
- Forbidden actions, especially direct pushes, destructive git commands, and broad refactors.
- Expected output, usually a draft PR and updated SPDD artifact if behavior changes.

### Phase 4: Infrastructure Evaluation

If local execution becomes resource-constrained or the work needs scheduled triggers, evaluate Kelos.

Success criteria:

- Agent definitions are version-controlled.
- Each task runs in a pod with explicit resource limits and credentials.
- GitHub issue or webhook triggers create tasks automatically.
- Logs, branch names, commit SHAs, PR URLs, and token usage are captured.

## Risks

| Risk                      | Impact                                                                  | Mitigation                                                                   |
| ------------------------- | ----------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| Tool maturity             | Fast-moving tools may break or change agent integrations.               | Pilot with disposable tasks before adopting.                                 |
| Hidden provider cost      | Free self-hosted platforms still consume model/API credits.             | Track model usage per run and prefer small tasks first.                      |
| Weak task prompts         | Agents fail or make broad changes when requirements are underspecified. | Generate task prompts from SPDD artifacts with explicit acceptance criteria. |
| Parallel branch conflicts | Multiple agents may touch the same files.                               | Use worktrees, one backlog item per branch, and avoid overlapping stories.   |
| Review fatigue            | More agent PRs can overload human review.                               | Limit concurrency and require draft PRs until trust improves.                |
| Secret exposure           | Agent containers may receive too many credentials.                      | Use least-privilege tokens and per-task credential injection.                |
| SPDD drift                | Agent changes may bypass prompt/canvas updates.                         | Require SPDD sync in task completion criteria when behavior changes.         |

## Recommendation

Start with **Kandev plus Ralphai**.

Kandev best satisfies the requested experience of defining agents, seeing progress, tracking work, and providing feedback. Ralphai best satisfies the immediate need to turn requirements, PRDs, or GitHub issues into isolated agent work that produces draft PRs with build/test feedback.

Use **OpenHands** if custom execution or SDK-level control becomes necessary. Move to **Kelos** only when local/self-hosted orchestration needs Kubernetes-native scheduling, trigger handling, resource limits, and declarative agent definitions.

Do not start with Optio, AgentsMesh, Agent Swarm, multiclaude, or Open Harness as the main project-management layer. They may be useful later as platform alternatives or execution components, but they are not the best first fit for a free self-hosted SPDD backlog workflow.

## Open Questions

- Should the backlog source of truth remain `requirements/*.md`, or should agent-executable work move to GitHub issues?
- Should Kandev tasks be manually curated at first, or should a script generate them from requirements files?
- What maximum parallelism is acceptable on the current machine before remote execution is required?
- Should GitHub Copilot cloud agent be allowed as an exception for simple issues even though it is not self-hosted?
- What approval gate is required before an agent may run tests that access network, Docker, or credentials?

## Next Step

Run a limited pilot with Kandev and Ralphai on one documentation-only requirement and one test-only requirement. Keep both outputs as draft PRs. Use the pilot to decide whether the missing piece is task import, runtime isolation, provider support, or review ergonomics before adopting heavier infrastructure.
