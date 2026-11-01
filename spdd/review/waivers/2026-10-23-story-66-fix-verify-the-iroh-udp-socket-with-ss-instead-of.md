## 2026-10-23 — Story 66 fix: verify the Iroh UDP socket with `ss` instead of `wait_for`

- Scope: infra/roles/kinhive/tasks/main.yml
- Why lightweight: Bugfix with a clear root cause — Ansible `wait_for` probes TCP, so it can never see a QUIC/UDP socket and timed out although both hosts had `0.0.0.0:20123/20124` + `[::]` correctly bound. Replaced with an `ss -ulnH sport = :<port>` check with retries.
- Risk check: Check-only change in the Ansible role; the runtime bind was verified live (`ss` shows `backend-rs` listening on both stacks). No app/runtime files touched.
- Follow-up: none; re-run verifies end-to-end.
