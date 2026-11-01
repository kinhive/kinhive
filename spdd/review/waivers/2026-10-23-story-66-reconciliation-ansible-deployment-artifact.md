## 2026-10-23 — Story 66 reconciliation (Ansible deployment artifact alignment)

- Scope: requirements/[User-story-66]ansible-deployment-for-mikrus-hosts.md
- Why lightweight: Docs-only reconciliation after the Story 66 implementation and its live gate landed — tick shipped acceptance criteria and set the story state to Implemented. No code changes.
- Risk check: Zero runtime impact (markdown only). Live gate evidence: playbook 24 ok / 0 failed / changed=0 on both hosts; e2e share→invite→redeem synced files; iptables INPUT byte counters proved direct QUIC (532 MB public IPv6 + 358 MB shared IPv4 vs 0.36 MB relay).
- Follow-up: two app defects surfaced by the live gate — (1) invites with `constraints` fail the entitlement claim ("ticket not issued by this node"), being fixed on branch `fix/entitlement-claim-lookup`; (2) `connectionPath` never reports direct/relay (`unknown` even mid-transfer) — candidate for a follow-up story.
