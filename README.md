# Kinhive

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/banner-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/banner-light.png">
    <img src="docs/assets/readme/banner-light.png" alt="Kinhive" width="820">
  </picture>
</p>

[![CI](https://github.com/kinhive/kinhive/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/kinhive/kinhive/actions/workflows/ci.yml) [![CodeQL](https://github.com/kinhive/kinhive/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/kinhive/kinhive/actions/workflows/codeql.yml) [![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-blue.svg)](LICENSE) [![GHCR: public images](https://img.shields.io/badge/ghcr.io-public%20images-blue.svg?logo=docker)](https://github.com/orgs/kinhive/packages)

**Share a folder with the people you choose — their devices keep it alive, not a cloud.**

Kinhive shares folders between computers, peer-to-peer. You publish a folder, send an invite link to the people you choose, and their devices each hold a copy. Files go directly between the machines; there is no cloud account and no central server in the middle.

> Polish version / Wersja polska: [README.pl.md](README.pl.md)

## Status

Kinhive is **pre-v1.0**, built in the open. Each feature below carries where it is today.

| What                                                                                                       | Status          |
| ---------------------------------------------------------------------------------------------------------- | --------------- |
| Owned Spaces — a live folder shared with a small group: invites, view-only or edit access, removing access | Available today |
| Pull-only holders — a peer keeps and serves a copy without gaining read access to it                       | In progress     |
| Frozen Spaces — publish a folder once; holders keep it alive and nobody can change it                      | Planned         |

## See it in action

![Sharing a folder: the owner creates an invite link, a second device joins, and the files arrive](docs/assets/readme/demo.gif)

## What Kinhive does

Kinhive has two kinds of shared folder, called **Spaces**. The main idea is the frozen Space: a folder published once, kept alive by the people who received a copy. The owned Space is the live variant for a small group.

|                     | Frozen Space                                                            | Owned Space                                                               |
| ------------------- | ----------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| What it is          | A folder published once as a fixed snapshot — the content never changes | A live folder that keeps syncing changes                                  |
| Who gets it         | The people you hand a copy at publication; a holder may pass it on      | The people you invite, one by one                                         |
| Who can change it   | Nobody                                                                  | The owner, and the editors the owner allows                               |
| Who keeps it online | Its holders — the publisher can walk away                               | The owner's node and its members                                          |
| Taking it back      | None after publication: no revocation, no delete                        | You can remove access; this ends future access, not copies already synced |
| Today               | Planned                                                                 | Available now                                                             |

- **Frozen Space (planned).** Publish a folder once, hand copies to the people you choose, and the content stays exactly as it was. Every holder is an equal seed: if the publisher's machine goes offline, the others keep serving it. Its shape is close to a torrent — no off switch once it is out — with one difference: the people who can get it are chosen by invite, not by a public link.
- **Owned Space (available today).** A live folder for a small group: changes appear on the other devices as they happen, and the owner decides who reads and who may edit. It is shared files, not a collaborative editor — there are no Google-Docs-style co-editing tools, comments, or plugins (neither today nor in the plans).

## What it replaces — and what it doesn't

Kinhive is not a better tool for every job. Here is where each alternative wins, and where Kinhive fits instead.

| Instead of                      | What it does better                                                                        | Where Kinhive fits instead                                                                                                                                                       |
| ------------------------------- | ------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dropbox, Google Drive, OneDrive | Hosted storage reachable anywhere, mobile and desktop apps, file history, support          | No cloud account and no hosted copy: your devices and the people you invite hold the files. No mobile apps, no support desk.                                                     |
| Syncthing                       | Mature, cross-platform (phones included), automatic discovery, active community            | Permissioned Spaces: invite people who are not your own devices, choose view-only or edit, remove access. For simple sync between your own machines, Syncthing is more polished. |
| Nextcloud                       | A full self-hosted cloud: accounts, calendars, contacts, document editing, plugins         | Nothing to run on a server and no user accounts; files live on the devices that hold them. No office suite, no calendars, no plugins.                                            |
| BitTorrent                      | Public distribution at massive scale — anyone with the torrent or magnet link can download | Private by design: invitation-only Spaces with per-Space access. A frozen Space has the torrent shape (holders keep it alive, no off switch) but only for the people you chose.  |

## How it works

### Devices talk to each other directly

```mermaid
flowchart LR
    A["Your device<br/>publishes the folder"] <-->|"direct, encrypted"| B["Friend's laptop<br/>holds a copy"]
    A <-->|"direct, encrypted"| C["Friend's NAS<br/>holds a copy"]
    B <-->|"direct, encrypted"| C
```

Every copy of Kinhive is a peer. Peers connect to each other directly and exchange files without an upload to a central service. When a direct connection is blocked by a network, an Iroh relay passes the encrypted packets along — the relay cannot read them. Connections are encrypted end-to-end (QUIC/TLS through Iroh), and every peer is identified by its own key: there are no usernames, passwords, or accounts.

### An invite link is the door

```mermaid
sequenceDiagram
    actor O as Owner
    participant N1 as Owner's device
    participant N2 as Friend's device
    O->>N1: Share a folder
    N1-->>O: Invite link (kinhive1_…)
    O->>N2: Send the link over any chat
    N2->>N1: Redeem it and pick a folder
    N1-->>N2: Files sync directly
```

To share a Space you create an invite link and hand it to someone however you like. They paste it into Kinhive, pick a local folder, and the Space starts syncing. Every Space has its own secret and its own rules: access to one Space says nothing about any other Space, and a link you sent to one person grants only what you chose for it.

### Who does what

- **Owner** — the person an owned Space belongs to. The owner hands out access and can take it back.
- **Member** — a person invited to read (or edit, if allowed). A member serves onward the bytes it already holds.
- **Pull-only holder (in progress)** — a peer that keeps a copy and serves it onward, so the content stays available, without gaining read access to it.

## Try it

There is no one-click installer yet; a node runs with Docker on a computer or small server — a machine with about 1 GB of memory is the design target. If someone invited you, follow the [joiner quickstart](docs/12-joiner-quickstart.md): from nothing installed to a synced folder. To run a node of your own, see the deployment docs starting at [docs/10-deployment.md](docs/10-deployment.md).

## For developers

Kinhive is open source under **AGPL-3.0-only**, written in Rust (axum, Iroh, SQLite) with a TypeScript web UI. Start with [CONTRIBUTING.md](CONTRIBUTING.md); the [technical guide](docs/14-technical-guide.md) covers capabilities, development commands, runtime model, HTTP API and configuration. Living specifications are in `specs/`, design records in `spdd/`, and work is tracked in [GitHub issues](https://github.com/kinhive/kinhive/issues).

## Documentation Map

- `packages/backend/README.md` - backend module and API details.
- `docs/05-project-structure-and-guidelines.md` - repository structure, working conventions, goals and non-goals.
- `docs/06-openapi-frontend-discovery.md` - OpenAPI generation and discovery.
- `docs/07-testing-strategy.md` - current test tiers, ports, and compose workflow.
- `docs/09-ci-performance-analysis.md` - CI and local build performance analysis.
- `docs/10-deployment.md` - production deployment on small self-hosted VPS hosts.
- `docs/11-synology-deployment.md` - running a node on a Synology NAS with a read-only source folder.
- `docs/12-joiner-quickstart.md` - joiner quickstart: install, join a Space, verify and measure the sync.
- `docs/13-logging-and-diagnostics.md` - logging, diagnostics and support escalation.
- `docs/14-technical-guide.md` - capabilities, development commands, runtime model, HTTP API and configuration.
- `docs/e2e-sync-flow-diagram.md` - traced owner-to-joiner sync flow over a Space Invite.
- `specs/` - living specifications for Space identity, sync, authorization, tickets, watcher behavior, UI, personas, web infrastructure and deployment security, plus the conformance audit.
- [GitHub issues](https://github.com/kinhive/kinhive/issues) - story cards (`type:story`) and the Projects board that mirrors them.
- `spdd/` - SPDD process artifacts, prompts, reviews, and analysis.
- `README.pl.md` - Polish translation of this document.
- `CONTRIBUTING.md` - development setup, SPDD workflow, CLA signing and pull request expectations.

## License

kinhive is licensed under the **GNU Affero General Public License v3.0 only** (`AGPL-3.0-only`); the full text is in [LICENSE](LICENSE).

Copyright (C) 2026 baterja and kinhive contributors.

The AGPL network clause applies here: anyone who runs a modified kinhive as a network service must offer the corresponding source to its users.

`packages/protocol` (`kinhive-protocol`) is licensed under **MIT OR Apache-2.0**; the full texts are in [packages/protocol/LICENSE-MIT](packages/protocol/LICENSE-MIT) and [packages/protocol/LICENSE-APACHE](packages/protocol/LICENSE-APACHE).

Contributions to the Project are accepted under the [Contributor License Agreement](CLA.md): You keep copyright in Your Contributions, and the Project may relicense them only under another OSI-approved open source license. By opening a pull request you agree to its terms.
