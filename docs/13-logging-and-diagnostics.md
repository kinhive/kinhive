# Logging and diagnostics

How to make a node say more, and what to attach when a sync problem needs a second pair of eyes. Written for whoever operates a node from `10-deployment.md`, `11-synology-deployment.md` or `12-joiner-quickstart.md`.

Two things get mixed up under pressure: turning the log up, and collecting evidence. They are separate here. `RUST_LOG` is the knob; the diagnostics bundle is the artefact, and the bundle deliberately carries no log.

## Contents

- [What the node logs by default](#what-the-node-logs-by-default)
- [Raising the filter with RUST_LOG](#raising-the-filter-with-rust_log)
- [What to raise, in order](#what-to-raise-in-order)
- [The diagnostics bundle](#the-diagnostics-bundle)
- [Worked example: a sync that never finishes](#worked-example-a-sync-that-never-finishes)
- [What not to put in a report](#what-not-to-put-in-a-report)

## What the node logs by default

Two layers decide the level, and the outer one wins.

- **The binary's default** is `kinhive_backend=info,warn`, set at `packages/backend/src/lib.rs:79` (the filter is built in the block at `:74-81`): our crate at `info`, every dependency — iroh, iroh-blobs, iroh-docs, axum, hyper — at `warn`.
- **The compose stack overrides it.** `docker-compose.prod.yml:111` sets `RUST_LOG: ${RUST_LOG:-info}`, so a deployed node with no `RUST_LOG` in its `.env` runs at `info` for every target, iroh included, and the binary's own default is never used. The dev/e2e compose (`docker-compose.yml:71`, `:126`) and `scripts/e2e-peers.sh` (`:239`, default `kinhive_backend=info,warn` at `:33`) behave the same way.

Know which layer you are reading before concluding anything. "Nothing was logged" from a deployed node is a statement about `info`, not about the filter in `lib.rs`.

Why raising the whole backend to `debug` is the wrong first move:

- **Our own crate already reports its decisions at `info`.** A joined Space with no live neighbours is re-dialled with a line that names it (`packages/backend/src/services/join_service.rs:535`); a doc sync session whose round never finished is rebuilt, at `warn` (`:522`). The per-Space phase progression is in the activity feed as well, not only in the log.
- **The part that is missing belongs to the transport, and no `kinhive_backend` level reaches it.** iroh's connection and path decisions are `DEBUG` events on their own targets — `iroh::_events::conn::connecting`, `iroh::_events::conn::connected`, `iroh::_events::path::selected`, `iroh::_events::relay::home_changed` — in the pinned iroh 1.6.0 (`Cargo.lock`). `kinhive_backend=debug` turns none of them on; the target decides, not our crate's level.
- **Volume is the cost.** `debug` for everything lifts the per-connection and per-blob detail of a whole transfer, and the backend container's log is a bounded ring: `docker-compose.prod.yml:91-94` sets `max-size: 10m` and `max-file: "3"`, so a verbose run rotates the window you were trying to capture away before it can be copied out.

So the useful moves are, in this order: read what is already there, then raise the iroh target you need, and only then consider our own crate.

## Raising the filter with RUST_LOG

`RUST_LOG` replaces the filter wholesale when it parses: `EnvFilter::try_from_default_env()` at `packages/backend/src/lib.rs:78`, with the line above as the fallback. An **unset or unparseable** value both take the fallback, so a typo turns the extra output off silently — the node runs at the default and the missing lines read as "nothing happened". After a change, confirm one line carrying the target you enabled before reading silence as a finding.

The value is a comma-separated list of directives: `target=level` for one target, a bare `level` for everything without a directive. The most specific target wins, so a narrow `iroh::_events=debug` sits on top of an overall `warn`.

Worked example — the event stream on, everything else as it was:

```bash
RUST_LOG=kinhive_backend=info,warn,iroh::_events=debug
```

Read as: our crate at `info`, every target without its own directive at `warn`, and the iroh event namespace at `debug`. Nothing else moves — the rest of iroh stays at `warn`, so a connection error is still visible without the per-connection chatter. When the question is "why does this peer never come up" rather than "what did this node do", widen to the whole crate:

```bash
RUST_LOG=kinhive_backend=info,warn,iroh=debug
```

Where the value goes:

- **Deployed stack:** the `.env` beside the compose file, next to `IROH_BIND_PORT`, `WEB_PORT` and `BACKEND_STATS_PORT`, then recreate the backend — `docker compose -f docker-compose.prod.yml up -d backend`. The value is read at container creation, so a `docker restart` keeps the old level. `${RUST_LOG:-info}` treats an empty `RUST_LOG=` as unset: leave the line out for the default instead of blanking it.
- **From the checkout:** `RUST_LOG=… pnpm dev:backend`.
- **Peer harness:** the same variable, forwarded to every peer process (`scripts/e2e-peers.sh:239`).
- **Not the web container.** It is Node, it logs on its own (`docker compose logs web`), and `RUST_LOG` does nothing for it. The filter is the backend's.

The value is read once, at startup; every change needs the process recreated.

## What to raise, in order

1. **Nothing yet.** Read the activity feed (the UI's stream, `GET /api/activity` → `activity.json` in the bundle) and `docker compose logs --since <when it broke> backend`. Our own `info` and `warn` lines usually name the class: a re-dial, a stalled session rebuild, a provider skipped as unreadable.
2. **`iroh::_events=debug`** when the question is connectivity or transport: did the node dial, did the handshake finish, which path is in use, did the home relay change.
3. **`iroh=debug`** when step 2 shows a peer that never connects and the event line alone does not say why.
4. **`kinhive_backend=debug`** last. It answers "what did the reconciler decide about this plan", and it is the volume-expensive one on a large tree. Append it to the same directive string instead of replacing the others.

## The diagnostics bundle

`GET /api/diagnostics/bundle` (DIAG-001) answers `application/zip`: one archive assembled on request, never written to disk, carrying the state the process already holds. It is the artefact to attach to a report.

**From the UI:** Settings → Diagnostics → **Export diagnostics** (`packages/web/src/client/components/SettingsTab.tsrx`). The saved file is named for the build and the collection time.

**From a shell**, on a node without a browser. Copy the node's admin token out of the data volume first, then fetch the archive through the web port (the backend publishes no TCP port on the host — `10-deployment.md` § Network perimeter):

```bash
docker compose -f docker-compose.prod.yml cp backend:/data/iroh/admin.token ./admin.token
ADMIN_TOKEN="$(cat ./admin.token)"
curl -fsS -H "Authorization: Bearer ${ADMIN_TOKEN}" \
  -OJ "http://<host>:<WEB_PORT>/api/diagnostics/bundle"
```

`-OJ` saves the file under the name the response carries. When the deployment pins `BACKEND_ADMIN_TOKEN`, use that value instead of the file — the file is the token the node generated on first boot and is stale once the variable is set.

What the archive contains, member by member (`specs/api-surface.md` § "Diagnostics Bundle"):

| Member                | Source                                                                          |
| --------------------- | ------------------------------------------------------------------------------- |
| `node-info.json`      | `GET /api/nodeInfo`                                                             |
| `config.json`         | the effective configuration the process runs                                    |
| `activity.json`       | `GET /api/activity`                                                             |
| `download-stats.json` | the per-provider download tracker                                               |
| `provider-stats.json` | `GET /api/contentProviders`                                                     |
| `client-events.json`  | the client error ring (DIAG-002)                                                |
| `blob-reclaim.json`   | the reclaimer's last completed run and the oldest staged plan's age (SPACE-012) |
| `collectedAt.json`    | `{"collectedAt": "<RFC 3339, UTC>"}`                                            |

**The archive carries no log content of any kind** (DIAG-001): the subscriber writes to stdout, so the process cannot read its own history. The collection timestamp — `collectedAt.json` inside the archive, the `x-kinhive-collected-at` header on the response — is what pairs the archive with the log taken beside it:

```bash
docker compose -f docker-compose.prod.yml logs --since <collectedAt> backend > kinhive-backend.log
```

Attach both. The archive says what state the node was in; the log says what it did in the window. Either on its own is half a report.

Two bounds and one neighbour. The archive is capped at 8 MiB and answers `413` naming the observed size and the cap rather than streaming an unbounded body, and its filename is `kinhive-diagnostics-<short-sha>-<collectedAt>.zip`, so the build in its name is the build in the report. DIAG-002 is the other direction: the web client posts its own JavaScript errors to `POST /api/diagnostics/client-event`, where a ring capped by `DIAGNOSTICS_MAX_CLIENT_EVENTS` (default 100) holds them for `client-events.json`. That is how a failure that only exists in the browser reaches the same archive.

## Worked example: a sync that never finishes

A joined Space has sat at `syncing` for an hour, the UI shows no error, and `docker compose logs backend` shows nothing past startup.

1. **Collect the state before changing anything.** Export the bundle (UI, or the `curl` above) and keep the log window:

```bash
docker compose -f docker-compose.prod.yml logs --since 1h backend > before.log
```

2. **Read the two provider files in the archive.** `provider-stats.json` and `download-stats.json` name the providers the node knows and the outcome for each — `successes`, `failures`, `throttles`, `avg_latency_ms`, and how long ago the last of each happened. A provider with failures and no recent success points at the transport; an empty provider set points at discovery or trust; the phase in `activity.json` (`queued`, `discovering-local-state`, `fetching-manifest`, `applying-plan`, `completed`, `error`) says where the Space stopped.

3. **Raise the event stream and recreate the backend.** Add the directive to the deployment's `.env`:

```bash
RUST_LOG=kinhive_backend=info,warn,iroh::_events=debug
```

```bash
docker compose -f docker-compose.prod.yml up -d backend
```

4. **Read the events by target.** The default `tracing_subscriber::fmt` output carries the target as the logger name, so each line below is filterable on its own:

   - `iroh::_events::conn::connecting` — the node started dialling a peer.
   - `iroh::_events::conn::connected` — the handshake finished; the line names the remote and the ALPN it opened.
   - `iroh::_events::path::selected` — the path the connection settled on, and the one it replaced. A switch to a relay path mid-transfer is the usual shape of a "stall" that is really a path loss.
   - `iroh::_events::relay::home_changed` — the home relay moved. Repeats point at an unstable relay rather than a broken Space.
   - `iroh::_events::conn::closed` — the connection ended. When it follows the last `path::selected` and no `completed` phase appears afterwards, the transfer died with the transport.

5. **Attach both files, plus the sentence that is in neither:** what you expected, what happened instead, and the step in this guide or in `12-joiner-quickstart.md` it maps to. The maintainer lines the archive up with the log by `collectedAt`.

## What not to put in a report

The rule in `12-joiner-quickstart.md` § "Report back" applies to every report, not only a joiner's: no host names, addresses, ports, URLs, tokens, invite strings, node ids or file paths. Describe the shape instead — "a relay-only pair", "a 60 MB file", "a joined Space with one peer".

The archive is not exempt. `node-info.json` names the node and its relay and direct addresses, and `activity.json` carries share and peer ids. It is meant for a private channel to the maintainer; for a public GitHub issue, hand the archive over privately or reduce it to the shapes above rather than pasting it.
