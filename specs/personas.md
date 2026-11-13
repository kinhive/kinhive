# Spec: Personas

> Living specification — always reflects the audience the product is built for.
> Updated when a decision changes who a surface serves.

This file records **who the interface is for** and what each surface may assume. It is
context for UI decisions, not a test contract: it carries no `*-NNN` IDs and no bound
tests. Behaviour lives in `specs/ui-components.md`; this file says which audience that
behaviour has to serve.

Source: the persona analysis in `spdd/analysis/ui-redesign/` and the Opus 5 review
(2026-11-03), condensed. Where the two disagree, this file wins and the analysis is
historical.

## § The Five Personas

| #   | Persona                           | Context                                                                 | Primary job                                                             | Default level                   |
| --- | --------------------------------- | ----------------------------------------------------------------------- | ----------------------------------------------------------------------- | ------------------------------- |
| P1  | **Ola, the folder owner**         | One laptop, 1–3 folders, shares family photos with 2–3 people           | Share a folder, see that it works, stop sharing                         | Basic                           |
| P2  | **Tomek, the invitee**            | Never chose the product; received an invite link                        | Open the link, get the files, know they are current                     | Basic, joiner                   |
| P3  | **Kasia, the family "IT person"** | 3–10 devices, 3–10 folders, mixed view/edit, a NAS as an always-on peer | Expiring invites, find an offline device, fix a conflict                | Basic, table view from 5+ items |
| P4  | **Marek, the NAS cluster owner**  | Synology/TrueNAS, 5–50 folders, 5–20 devices                            | Map NAS shares to folders, per-folder permissions, diagnose a slow peer | Operator                        |
| P5  | **Piotr, the self-host operator** | Runs the deployment, upgrades and backups of the app itself             | Confirm node health, upgrade safely, export an audit                    | Operator                        |

P5 is a hat P4 also wears; it is a separate row because the questions differ.

## § What Each Level Shows

Three levels, and a feature belongs to exactly one of them by default:

- **Basic** — visible without any switch. Everything P1 and P2 need to finish their job.
- **Network** — on the object, behind `Szczegóły` on that folder or device. P3 territory.
- **Operator** — behind `Tryb administratora`. P4 and P5 territory.

The tiering of individual features is recorded in the analysis; the rule this file fixes is
that **a power feature never changes a Basic surface silently**. When an operator turns on
re-sharing, the affected folder carries a visible chip in Basic. When a grant widens access,
Basic says so.

## § Feature Tiering

Where each feature lives by default. A feature belongs to exactly one tier; the "surface"
column names the place a user finds it, and the last column names what goes wrong when the
tier is wrong.

| Feature                          | Tier                                                                        | Surface                                                          | Failure mode if wrong                                                      |
| -------------------------------- | --------------------------------------------------------------------------- | ---------------------------------------------------------------- | -------------------------------------------------------------------------- |
| Create a folder from a directory | Basic                                                                       | Primary `+ Dodaj` action                                         | Hidden from P1: dead product. Offering files as destinations: P2 confusion |
| Invite by link                   | Basic                                                                       | `Udostępnij` on every owned folder                               | Shown to a joiner: implies they can invite, which re-share may not allow   |
| View vs edit                     | Basic                                                                       | Two options in the share dialog                                  | Hidden: everyone gets the default; accidental edit access                  |
| Revoke a device / stop sharing   | Basic                                                                       | `⋯` on the device row; `Przestań udostępniać` in the danger zone | Hidden: P1 feels trapped. Too prominent: accidental revokes                |
| Sync progress                    | Basic                                                                       | Chip plus the status line; numbers on hover or detail            | Hidden: "is it working?" stays unanswered                                  |
| Conflicts                        | Basic, only when present                                                    | `Wymaga uwagi` plus a folder banner                              | Hidden: silent divergence, the worst trust failure                         |
| Activity feed                    | Basic in human sentences; raw refs Operator                                 | `Ostatnie zmiany`                                                | Raw refs shown to P1: noise. Missing for P4: no audit                      |
| Pending invites and their status | Basic                                                                       | `Zaproszenia` block in the folder detail                         | Hidden from P1: cannot handle "lost link" or "did they join?"              |
| Use limit and expiry             | Basic, controls folded under `Opcje linku`                                  | Share dialog                                                     | Shown unfolded: decision fatigue. Missing: links that live forever         |
| Per-folder device list           | Basic for name, access and online state; Network for path, direction, state | `Kto ma dostęp`                                                  | Raw fields in Basic: today's main failure                                  |
| Locations                        | Operator to configure; Basic only through the picker                        | `Administracja → Lokalizacje`                                    | Shown to P1: fear. Hidden from P4: cannot model the NAS                    |
| Trust grants                     | Network per folder; Operator as a matrix                                    | Folder `Szczegóły → Uprawnienia sieciowe`                        | Shown to P1: accidental exposure. Hidden from P4: no control               |
| Re-share                         | Network, plus a Basic chip when on                                          | Device row `⋯ → Pozwól udostępniać dalej`                        | Silent in Basic: P1 does not know third parties can get in                 |
| Write-forward                    | Operator                                                                    | Matrix legend and device technical details                       | Shown to P3: unexplainable                                                 |
| Purge                            | Network, in the danger zone with typed confirmation                         | Folder `Strefa niebezpieczna`                                    | Hidden from P1/P2: cannot reclaim disk. One click away: data loss          |
| Content providers                | Operator; a Network summary ("Kopie: 3 urządzenia")                         | `Administracja → Źródła`                                         | Shown to P1: jargon. Hidden from P4: cannot diagnose who serves            |
| Node identity, relay, addresses  | Operator                                                                    | `Administracja → Węzeł`                                          | Shown in `Przegląd`: scares P1                                             |
| Event compaction                 | Operator                                                                    | `Administracja → Konserwacja`                                    | Exposed: destructive maintenance run by a curious user                     |
| Deployment, upgrades, logs       | Operator, links and version only                                            | `Administracja → Węzeł`                                          | The UI cannot upgrade; it shows the version and links to the docs          |

Two rules follow from the table and are not negotiable:

- **Promotion is a decision, not a default.** Moving a feature up a tier means a Basic
  surface gains it; that is a product decision, recorded in the PR that does it.
- **The device list is split, not moved.** Access and online state are Basic; transport
  detail is Network. A single list serving both tiers shows P1 the raw fields.

## § Naming Rules

One word per concept, in every level. Operator mode adds the API name in parentheses; it
never swaps the word.

| Concept           | UI (PL)                              | UI (EN)                | Never in Basic                  |
| ----------------- | ------------------------------------ | ---------------------- | ------------------------------- |
| Synced folder     | Folder                               | Folder                 | "Space", "Przestrzeń", "udział" |
| Invite string     | Link zaproszenia                     | Invite link            | "Space Invite", "ticket link"   |
| Issuance record   | Zaproszenie                          | Invite                 | "ticket", "bilet"               |
| Redeemed right    | Dostęp                               | Access                 | "entitlement"                   |
| Participant       | Urządzenie (nickname: "Laptop Ani")  | Device                 | "peer", "węzeł", "Osoba"        |
| This node         | Ten komputer / Operator: Węzeł       | This device / Node     | "nodeId"                        |
| Access level      | Może wyświetlać / Może edytować      | Can view / Can edit    | "Read/Write", "view-only"       |
| Trust grant       | Uprawnienia sieciowe                 | Network permissions    | "trust grant", "grant"          |
| Re-share          | Udostępnianie dalej                  | Re-sharing             | — (a chip when on)              |
| Purge             | Usuń folder i dane z tego urządzenia | Remove folder and data | — (danger zone)                 |
| Storage root      | Lokalizacja                          | Location               | "mount"                         |
| Content providers | Kopie / Źródła                       | Copies / Sources       | "swarm", "provider"             |
| Connection path   | bezpośrednie / przez przekaźnik      | direct / via relay     | "relay" as a noun in Basic      |
| Attention list    | Wymaga uwagi                         | Needs attention        | —                               |

Terms that never appear in Basic: peer, node, ticket, entitlement, trust, grant, relay,
swarm, provider, mount, Space, ALPN, any hex ID.

## § The Participant Is a Device

The backend identity is a node: a device, not a person. The UI therefore says
**Urządzenie**, never "Osoba". Revoking "Ania" would leave her phone with access, and a
person-shaped label promises something the model cannot deliver.

A nickname is a display label on a device. Grouping several devices under one nickname is a
UI affordance, and "Odbierz dostęp wszystkim urządzeniom Ani" is a loop over devices, not a
person entity.

## § What Basic Must Never Claim

- **Revocation is not deletion.** Copies already downloaded stay on the other device. Every
  revoke and purge says so.
- **A mirror is not a backup.** Deletes propagate. The words "kopia zapasowa" stay out of
  the UI until a backup Space ships.
- **No invented throughput.** Byte rates and ETAs appear only when the API carries byte
  counters.
- **No "Zaawansowane" junk drawer.** Detail lives on its object; the operator area has
  fixed, named sections.

## § Attention Queue Thresholds

The queue answers "does anything need me?" and stays empty when nothing does. To keep it
from becoming noise:

- an offline device enters the queue after 24 hours, not after a missed poll;
- an invite enters it when it expires within 48 hours;
- a conflict or a sync error enters it immediately;
- the queue caps at five rows plus `+N`;
- an empty queue is not drawn at all.

## § Measuring Success

The product is self-hosted and private, so there is no telemetry. Success is measured with
moderated sessions and opt-in local counters:

| Metric                                                         | Target                                 |
| -------------------------------------------------------------- | -------------------------------------- |
| First launch → invite link copied (P1, n≥5)                    | Median under 2 min, no help            |
| Invite link → joined (P2)                                      | Median under 90 s                      |
| Stall diagnosed from `Wymaga uwagi` without logs (P3/P4)       | 4 of 5 under 3 min                     |
| Jargon in support questions (peer, ticket, entitlement, grant) | Trending to zero outside operator mode |

## § Using This File

A UI change names the persona it serves in its PR body. A surface that serves none of the
five is either a power feature that belongs in Operator, or it does not belong in the
product.
