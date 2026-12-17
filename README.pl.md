# Kinhive

[![CI](https://github.com/kinhive/kinhive/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/kinhive/kinhive/actions/workflows/ci.yml) [![CodeQL](https://github.com/kinhive/kinhive/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/kinhive/kinhive/actions/workflows/codeql.yml) [![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-blue.svg)](LICENSE) [![GHCR: public images](https://img.shields.io/badge/ghcr.io-public%20images-blue.svg?logo=docker)](https://github.com/orgs/kinhive/packages)

Bezpieczna synchronizacja plików peer-to-peer w oparciu o Iroh.

> Wersja angielska / English version: [README.md](README.md)

Kinhive to monorepo do udostępniania lokalnych folderów jako kontrolowanych dostępem przestrzeni peer-to-peer (Spaces). Łączy backend w Rustcie (Iroh, axum, SQLite, Cedar) z interfejsem web Ripple/TSRX serwowanym przez mały proxy HTTP w Node.

## Aktualne możliwości

- Tworzenie Space z lokalnego folderu i publikowanie zmian plików przez Iroh docs/blobs.
- Zapraszanie drugiego peera czytelnym stringiem Space Invite (`kinhive1_...`) tworzonym przez `POST /api/invites/create`.
- Realizacja zaproszeń przez `POST /api/invites/redeem` i synchronizacja Space do lokalnej ścieżki.
- Synchronizacja dwukierunkowa dla Space z uprawnieniem Write oraz synchronizacja tylko do odczytu dla Space z uprawnieniem Read.
- Pobieranie zawartości równolegle od wielu providerów (`GET /api/contentProviders`, `MAX_CONCURRENT_DOWNLOADS`).
- Śledzenie postępu synchronizacji, konfliktów systemu plików, aktywności, wydanych/dołączonych ticketów, uprawnień i grantów peerów.
- Rozwiązywanie konfliktów z poziomu UI albo przez `POST /api/conflicts/resolve` i `POST /api/conflicts/resolve-all`.
- Wymuszanie ograniczeń ticketów i uprawnień politykami Cedar oraz projekcjami opartymi na event sourcingu.
- Zarządzanie kierunkowymi grantami zaufania per Space oraz peerami do odkrycia (`/api/trust/*`).
- Uwierzytelnianie każdej trasy HTTP per-węzłowym tokenem admina (`specs/operator-auth.md`).
- Kompaktowanie strumienia zdarzeń cyklicznie lub na żądanie (`POST /api/admin/compact`).
- Przycinanie wygasłych, niewykorzystanych linków zaproszeń po oknie retencji (`POST /api/admin/prune-invites`, `INVITE_LINK_RETENTION_DAYS`).
- Opcjonalne, ścisłe sprawdzanie białej listy peerów przez `IROH_PEER_WHITELIST=strict`.

## Szybki start

### Wymagania

- Node.js 26 (`.nvmrc`)
- pnpm 12.16.1 (`packageManager` w `package.json`)
- Rust stable (`rust-toolchain.toml`)
- Docker — wyłącznie do testów wielu peerów przez compose

### Instalacja i uruchomienie

```bash
pnpm install
pnpm dev:all
```

Domyślnie uruchamia się:

- API backendu na `http://localhost:46815`
- UI web na `http://localhost:3000`

Uruchom każdą stronę osobno, jeśli potrzeba:

```bash
pnpm dev:backend
pnpm dev:web
```

Dla dwóch lokalnych peerów bez Dockera:

```bash
pnpm dev:peer1
pnpm dev:peer2
```

`dev:peer1` używa portu web `3000`, portu backendu `46815` i katalogu `.data/iroh-peer1`. `dev:peer2` używa portu web `3002`, portu backendu `46817` i katalogu `.data/iroh-peer2`.

## Komendy deweloperskie

```bash
# Budowanie web i backendu
pnpm build

# Budowanie tylko jednej strony
pnpm build:web
pnpm build:backend

# Testy backendu (cargo nextest)
pnpm test:backend          # pełny zestaw testów backendu
pnpm test:backend:fast     # tylko testy jednostkowe
pnpm test:backend:integ    # tylko testy integracyjne
pnpm test:backend:memory   # testy budżetu pamięci (każdy w osobnym procesie)

# Testy jednostkowe i integracyjne frontendu
pnpm test:frontend:unit
pnpm test:frontend:integration

# Pełny łańcuch testów frontendu, łącznie z Playwrightem
pnpm test:frontend

# Główny lokalny workflow E2E
pnpm test:e2e

# Podział Playwrighta wg tagów
pnpm test:e2e:quick        # wszystko poza specami otagowanymi @docker
pnpm test:e2e:compose      # speki @docker na stosie compose

# E2E API backendu (Vitest)
pnpm test:e2e:backend

# Sprawdzenia równoważne CI
pnpm test:ci

# Formatowanie i lintowanie
pnpm format:check
pnpm lint
```

Wygenerowane artefakty OpenAPI są commitowane i sprawdzane przez CI:

```bash
pnpm generate:openapi      # JSON z backendu + wygenerowane typy TypeScript
pnpm generate:openapi:zod  # schematy zod wygenerowane z OpenAPI
pnpm check:openapi:generated
```

Pomocnicze skrypty utrzymaniowe repozytorium:

```bash
pnpm check:spec-links      # weryfikacja linków między specs, docs i artefaktami planowania
```

## Test wielu peerów przez Docker Compose

Stos compose uruchamia dwa izolowane peery w sieci mostkowej, z osobnymi kontenerami backendu i web.

```bash
docker compose up --build --wait -d
pnpm test:e2e:compose
docker compose down -v
```

Domyślne porty compose celowo omijają zwykłe porty deweloperskie:

| Usługa         | Port kontenera | Port hosta |
| -------------- | -------------- | ---------- |
| peer-1 web     | 3000           | 13000      |
| peer-2 web     | 3002           | 13002      |
| peer-1 backend | 46815          | 13815      |
| peer-2 backend | 46817          | 13817      |

Nadpisz przez `PEER1_WEB_PORT`, `PEER2_WEB_PORT`, `PEER1_BACKEND_PORT` i `PEER2_BACKEND_PORT`. Szczegóły dla hosta/devcontainerów: `compose-e2e.env` i `docs/07-testing-strategy.md` (angielskie).

Dla wdrożeń produkcyjnych (reverse proxy, TLS, autoryzacja) patrz `docs/10-deployment.md`, `docker-compose.prod.yml` oraz playbooki Ansible w `infra/`.

## Układ repozytorium

```text
.
├── packages/
│   ├── backend/              # Backend w Rustcie: Iroh, axum, SQLite, Cedar
│   │   ├── src/
│   │   │   ├── domain/       # zdarzenia, reduktory, polityki, zaproszenia do Space
│   │   │   ├── fs/           # watchery systemu plików i walidacja ścieżek
│   │   │   ├── handlers/     # handlery HTTP pogrupowane wg obszarów API
│   │   │   ├── protocol/     # protokół ALPN roszczeń uprawnień (entitlement claim)
│   │   │   ├── services/     # usługi orkiestracji peerów i synchronizacji
│   │   │   ├── store/        # sklepy SQLite i cache'e projekcji
│   │   │   ├── sync/         # cykl życia read-sync i postęp
│   │   │   ├── app_state.rs  # współdzielony stan aplikacji i uchwyty zamknięcia
│   │   │   ├── routes.rs     # tablica tras HTTP i dokument OpenAPI
│   │   │   ├── startup.rs    # tożsamość węzła, endpoint i fabryka aplikacji
│   │   │   └── lib.rs        # kompozycja modułów i publiczne re-eksporty
│   │   ├── tests/            # testy integracyjne backendu
│   │   └── README.md         # dokumentacja backendu
│   └── web/                  # Frontend Ripple/TSRX i serwer proxy Node
│       ├── e2e/              # speki UI smoke Playwright
│       ├── src/client/       # UI, hooki, klient REST, wygenerowane typy OpenAPI
│       └── src/server.mts    # serwer statyczny i proxy /api
├── tests/e2e/                # speki i helpery E2E (Playwright, Vitest)
├── docs/                     # dokumentacja dla współpracowników i procesów
├── specs/                    # żywe specyfikacje aktualnego zachowania
├── spdd/                     # artefakty procesu SPDD: prompty, analizy, review
├── infra/                    # wdrożenie Ansible na małych, self-hosted VPS
├── scripts/                  # narzędzia repo: checke OpenAPI, linki speców, hooki
├── docker-compose.yml        # lokalny stos testowy dwóch peerów
├── docker-compose.prod.yml   # produkcyjny stos compose
└── playwright.config.ts      # główna konfiguracja Playwright (tests/e2e)
```

## Model runtime'u

Space jest podstawową jednostką udostępniania. Jest oparty na przestrzeni nazw Iroh docs, ma stabilną tożsamość kryptograficzną, przechowuje metadane w dokumencie, a lokalny katalog główny trzyma prywatnie w lokalnym stanie SQLite.

Space z uprawnieniem Write uruchamia najpierw watcher systemu plików, a read-sync dopiero po zakończeniu początkowego baseline'u watchera. Dzięki temu read-sync nie pobiera ponownie plików, które już istnieją lokalnie. Space tylko do odczytu pomija watcher i uruchamia read-sync bezpośrednio.

Synchronizacja używa Iroh docs do metadanych i Iroh blobs do zawartości. Błędy per plik są zapisywane jako konflikty, dzięki czemu pętla synchronizacji przetwarza dalej pozostałe pliki. Konflikty są widoczne przez `GET /api/shareConflicts?shareId=...` i pokazywane w UI, gdzie można rozwiązywać je pojedynczo lub hurtem. Pobieranie zawartości może równolegle korzystać z kilku providerów dla tego samego bloba.

Tickety i zaufanie peerów są oparte na event sourcingu. Wydane tickety, uprawnienia, granty peerów i unieważnienia są dopisywane jako zdarzenia i materializowane w cache'ach projekcji. Polityki Cedar oceniają ograniczenia ticketów i uprawnień, w tym cykliczne wymuszanie wygaśnięcia. Strumień zdarzeń jest okresowo snapshotowany i kompaktowany, żeby ograniczyć wzrost storage'u.

## HTTP API

Backend serwuje endpointy REST na `BACKEND_STATS_PORT` (domyślnie na dual-stack loopback `127.0.0.1` oraz `::1`) i udostępnia OpenAPI pod `/api/openapi.json`. Serwer web proxyuje każde żądanie `/api/*` do backendu. Każda trasa — łącznie z dokumentem OpenAPI — wymaga tokena admina węzła w nagłówku `Authorization: Bearer <token>` (`specs/operator-auth.md`); token leży w `<IROH_DATA_DIR>/admin.token` (albo w `BACKEND_ADMIN_TOKEN`), a UI web pyta o niego przy wejściu.

Główne grupy endpointów:

| Obszar      | Endpointy                                                                                                                                                                                                                                                                                                                                                   |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| System      | `GET /api/openapi.json`, `GET /api/nodeInfo`, `GET /api/mounts`, `GET /api/contentProviders`, `GET /api/activity`                                                                                                                                                                                                                                           |
| Spaces      | `GET /api/sharesList`, `POST /api/shareCreate`, `POST /api/shareRemove`, `GET /api/shareSyncProgress`, `GET /api/shares/{id}/available`, `GET /api/shares/{id}/freed`, `POST /api/shareFreePath`, `POST /api/shareRestorePath`, `GET /api/shares/{id}/compat`, `GET /api/shares/{id}/selection`, `PUT /api/shares/{id}/selection`, `POST /api/validatePath` |
| Konflikty   | `GET /api/shareConflicts`, `POST /api/conflicts/resolve`, `POST /api/conflicts/resolve-all`                                                                                                                                                                                                                                                                 |
| Zaproszenia | `POST /api/invites/create`, `GET /api/invites/list`, `POST /api/invites/redeem`                                                                                                                                                                                                                                                                             |
| Tickety     | `GET /api/tickets/issued`, `GET /api/tickets/joined`, `POST /api/tickets/revoke`, `POST /api/tickets/constraints`                                                                                                                                                                                                                                           |
| Uprawnienia | `GET /api/entitlements`, `POST /api/entitlements/revoke`                                                                                                                                                                                                                                                                                                    |
| Peery       | `GET /api/peers`, `POST /api/peers/label`, `POST /api/peers/grant`, `POST /api/peers/revoke`, `POST /api/peers/revokeShare`, `GET /api/sharePeers`                                                                                                                                                                                                          |
| Zaufanie    | `GET /api/trust/grants`, `POST /api/trust/grant`, `DELETE /api/trust/grant`, `GET /api/trust/peers`, `GET /api/trust/discoverable`, `POST /api/trust/new-space-default`                                                                                                                                                                                     |
| Admin       | `POST /api/admin/compact`, `POST /api/admin/prune-invites`                                                                                                                                                                                                                                                                                                  |
| Diagnostyka | `GET /api/diagnostics/bundle`, `POST /api/diagnostics/client-event`                                                                                                                                                                                                                                                                                         |

## Zmienne środowiskowe

### Backend

| Zmienna                                | Domyślna                                       | Cel                                                                             |
| -------------------------------------- | ---------------------------------------------- | ------------------------------------------------------------------------------- |
| `BACKEND_STATS_PORT`                   | `46815`                                        | Port HTTP API dla `kinhive-backend`                                             |
| `BACKEND_STATS_HOST`                   | `127.0.0.1,::1`                                | Lista adresów bindowania HTTP API rozdzielana przecinkami (w kontenerach: `::`) |
| `BACKEND_ADMIN_TOKEN`                  | generowany                                     | Nadpisanie tokena admina (domyślnie: `<IROH_DATA_DIR>/admin.token`)             |
| `IROH_DATA_DIR`                        | `.data/iroh`                                   | Katalog stanu backendu dla danych Iroh i SQLite                                 |
| `IROH_BIND_PORT`                       | nieustawiony (efemeryczny)                     | Przypięcie portu gniazda QUIC/UDP Iroh (dla statycznych przekierowań)           |
| `IROH_PEER_WHITELIST`                  | tryb otwarty                                   | `strict` — odrzuca peerów spoza białej listy na zarządzanych ALPN               |
| `RUST_LOG`                             | `kinhive_backend=info,warn` (`info` w compose) | Filtr tracingu Rusta                                                            |
| `HEALTH_PROBE_HOST`                    | `127.0.0.1`                                    | Docelowy host sprawdzany przez binarkę `health-probe`                           |
| `SYNC_LOOP_INTERVAL_SECS`              | `3`                                            | Interwał głównej pętli synchronizacji                                           |
| `SYNC_PROGRESS_THROTTLE_MS`            | `750`                                          | Minimalny interwał między aktualizacjami postępu                                |
| `AUTH_ENFORCEMENT_INTERVAL_SECS`       | `10`                                           | Interwał cyklicznego wymuszania wygaśnięcia uprawnień                           |
| `SHARE_IMPORT_TIMEOUT_SECS`            | `10`                                           | Timeout importu dokumentu przy realizacji zaproszenia                           |
| `SHARE_MANIFEST_TIMEOUT_SECS`          | `2`                                            | Timeout jednej próby pobrania manifestu                                         |
| `SHARE_MANIFEST_MAX_ATTEMPTS`          | `50`                                           | Maksymalna liczba prób pobrania manifestu                                       |
| `MAX_CONCURRENT_DOWNLOADS`             | `3`                                            | Maks. równoległych pobrań od providerów dla jednego bloba                       |
| `PROVIDER_CONNECT_TIMEOUT_MS`          | `30000`                                        | Czas na połączenie z jednym providerem przed przejściem do następnego           |
| `CONTENT_FETCH_TIMEOUT_SECS`           | `600`                                          | Górna granica jednego pobrania bloba u wszystkich jego providerów               |
| `APPLY_BATCH_BYTE_BUDGET_MIB`          | `256`                                          | Maksymalna liczba MiB buforowanych treści w jednej paczce apply                 |
| `PROVIDER_FAILURE_THRESHOLD`           | `3`                                            | Kolejne błędy providera, po których provider jest parkowany                     |
| `STORE_MAX_ACTIVITY_EVENTS`            | `200`                                          | Limit zdarzeń aktywności w pamięci                                              |
| `STORE_SNAPSHOT_THRESHOLD`             | `100`                                          | Liczba zdarzeń przed snapshotem projekcji                                       |
| `MIRROR_CURSOR_BATCH_SIZE`             | `2048`                                         | Rozmiar strony kursora mirrora                                                  |
| `EVENT_STREAM_RETENTION_DAYS`          | `90`                                           | Minimalny wiek zdarzeń kwalifikujących się do kompaktowania                     |
| `COMPACTION_IDLE_THRESHOLD_SECS`       | `120`                                          | Sekundy bezczynności, po których węzeł liczy się jako idle do kompaktowania     |
| `COMPACTION_INTERVAL_DAYS`             | `30`                                           | Minimalna liczba dni między automatycznymi kompaktowaniami                      |
| `COMPACTION_EVENT_THRESHOLD`           | `5000`                                         | Liczba nowych zdarzeń wymuszająca wcześniejsze kompaktowanie                    |
| `INVITE_LINK_RETENTION_DAYS`           | `30`                                           | Liczba dni, przez które wygasły niewykorzystany link zaproszenia jest zachowany |
| `INVITE_RETENTION_SWEEP_INTERVAL_SECS` | `3600`                                         | Odstęp między przebiegami przycinania wygasłych linków zaproszeń                |
| `DIAGNOSTICS_MAX_CLIENT_EVENTS`        | `100`                                          | Maks. liczba raportów błędów klienta zachowanych dla paczki diagnostycznej      |
| `BLOB_RECLAIM_STALL_INTERVALS`         | `15`                                           | Interwały przed zgłoszeniem zastoju odzyskiwania blobów                         |

Strojenie watchera systemu plików (`packages/backend/src/fs/watcher_config.rs`):

| Zmienna                                | Domyślna | Cel                                                      |
| -------------------------------------- | -------- | -------------------------------------------------------- |
| `WATCHER_DEBOUNCE_TIME_MS`             | `500`    | Okno debounce pochłaniające zapisy edytora               |
| `WATCHER_DEBOUNCE_MAX_EVENTS`          | `100`    | Liczba zdarzeń wyzwalająca flush przy masowym kopiowaniu |
| `WATCHER_POLL_MIN_SECS`                | `10`     | Dolna granica pollingu zastępczego                       |
| `WATCHER_POLL_MAX_SECS`                | `120`    | Górna granica pollingu zastępczego (backoff w spoczynku) |
| `WATCHER_POLL_BACKOFF_FACTOR`          | `2`      | Wykładniczy czynnik backoffu pollingu                    |
| `WATCHER_CACHE_MAX_FILES_PER_DIR`      | `5000`   | Limit rozmiaru indeksu watchera per katalog              |
| `WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR` | `524288` | Limit bajtów ścieżek per katalog                         |
| `WATCHER_PHASE2_PARALLELISM`           | `8`      | Równoległość drugiej fazy watchera (1–32)                |
| `WATCHER_LINUX_NICE_LEVEL`             | `10`     | Poziom nice dla wątków pollingu na Linuksie              |
| `WATCHER_FORCE_POLLING`                | `false`  | Pomija notify i zawsze używa pollingu (testy/debug)      |
| `WATCHER_INITIAL_SCAN_TIMEOUT_SECS`    | `60`     | Limit blokowania read-sync przy starcie i dołączeniach   |

### Web

| Zmienna              | Domyślna w skryptach | Cel                                                                                                        |
| -------------------- | -------------------- | ---------------------------------------------------------------------------------------------------------- |
| `WEB_PORT`           | `3000`               | Port serwera web                                                                                           |
| `WEB_HOST`           | `127.0.0.1`          | Adres bindowania serwera web (brak = loopback, pusty = wszystkie interfejsy)                               |
| `BACKEND_STATS_HOST` | `localhost`          | Host, na który proxy `/api` przekazuje żądania                                                             |
| `BACKEND_STATS_PORT` | `46815`              | Port API backendu używany przez proxy                                                                      |
| `NODE_ENV`           | nieustawiona         | Przy `test` korzysta z `.env.test`, w przeciwnym razie z `.env.local`, jeśli `WEB_PORT` nie jest ustawiony |

## Mapa dokumentacji

- `packages/backend/README.md` — szczegóły modułu backendu i API.
- `docs/05-project-structure-and-guidelines.md` — struktura repozytorium, konwencje pracy, cele i nie-cele.
- `docs/06-openapi-frontend-discovery.md` — generowanie i discovery OpenAPI.
- `docs/07-testing-strategy.md` — aktualne poziomy testów, porty i workflow compose.
- `docs/09-ci-performance-analysis.md` — analiza wydajności CI i buildów lokalnych.
- `docs/10-deployment.md` — wdrożenie produkcyjne na małych, self-hosted VPS.
- `docs/11-synology-deployment.md` — węzeł na Synology NAS z folderem źródłowym tylko do odczytu.
- `docs/12-joiner-quickstart.md` — szybki start dla dołączającego: instalacja, dołączenie do Space, weryfikacja i pomiar synchronizacji (dokument angielski, z polskim tłumaczeniem `docs/12-joiner-quickstart.pl.md`).
- `docs/13-logging-and-diagnostics.md` — logi, diagnostyka i eskalacja do wsparcia.
- `docs/e2e-sync-flow-diagram.md` — prześledzony przepływ synchronizacji owner → joiner przez Space Invite.
- `specs/` — żywe specyfikacje tożsamości Space, synchronizacji, autoryzacji, ticketów, zachowania watchera, UI, person, infrastruktury web i bezpieczeństwa wdrożenia, a także conformance audit.
- [GitHub issues](https://github.com/kinhive/kinhive/issues) — karty stories (`type:story`) i board Projects, który je odzwierciedla.
- `spdd/` — artefakty procesu SPDD: prompty, analizy i review.
- `CONTRIBUTING.md` — konfiguracja środowiska, workflow SPDD, podpisywanie CLA i wymagania dla pull requestów (dokument angielski).

Pozostała dokumentacja projektu jest po angielsku; ten plik jest tłumaczeniem `README.md`.

## Licencja

kinhive jest udostępniany na licencji **GNU Affero General Public License v3.0 only** (`AGPL-3.0-only`); pełny tekst w [LICENSE](LICENSE).

Copyright (C) 2026 baterja i współtwórcy kinhive.

Klauzula sieciowa AGPL ma tu zastosowanie: kto uruchamia zmodyfikowany kinhive jako usługę sieciową, musi zaoferować jej użytkownikom odpowiadający kod źródłowy.

`packages/protocol` (`kinhive-protocol`) jest udostępniany na licencji **MIT OR Apache-2.0**; pełne teksty w [packages/protocol/LICENSE-MIT](packages/protocol/LICENSE-MIT) i [packages/protocol/LICENSE-APACHE](packages/protocol/LICENSE-APACHE).

Wkłady do projektu są przyjmowane na podstawie [Contributor License Agreement](CLA.md): zachowujesz prawa autorskie do swoich wkładów, a projekt może objąć je inną licencją tylko zatwierdzoną przez OSI. Otwierając pull request, zgadzasz się na jego warunki.
