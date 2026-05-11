# Kinhive

Bezpieczna synchronizacja plików peer-to-peer przez Iroh.

Kinhive to monorepo do udostępniania lokalnych folderów jako kontrolowanych dostępem Space'ów peer-to-peer. Łączy backend w Rust oparty na Iroh, axum, SQLite i Cedar z webowym UI Ripple/TSRX serwowanym przez niewielki proxy HTTP w Node.

> Uwaga o nazwie: katalog repozytorium nadal nazywa się `kinhive`, natomiast artefakty pakietów, Dockera i UI w większości używają nazwy `kinhive`. Story 35 śledzi oczyszczanie nazewnictwa w całym projekcie.

## Aktualne możliwości

- Tworzenie Space'a z lokalnego folderu i publikowanie zmian plików przez Iroh docs/blobs.
- Zapraszanie innego peera przez czytelny dla użytkownika ciąg Space Invite (`shinv1_...`) utworzony przez `POST /api/invites/create`.
- Odbieranie zaproszeń przez `POST /api/invites/redeem` i synchronizacja Space'a do lokalnej ścieżki root.
- Dwukierunkowy sync dla Space'ów z uprawnieniami Write oraz sync tylko do odczytu dla Space'ów Read.
- Śledzenie postępu synchronizacji, konfliktów systemu plików, aktywności, wystawionych/dołączonych ticketów, entitlementów i uprawnień peerów.
- Egzekwowanie ograniczeń ticketów i entitlementów przez polityki Cedar oraz projekcje event-sourcowane.
- Opcjonalna ścisła kontrola whitelisty peerów przez `IROH_PEER_WHITELIST=strict`.

## Szybki start

### Wymagania

- Node.js 24 (`.nvmrc`)
- pnpm 10.33.0 (`packageManager` w `package.json`)
- Rust stable (`rust-toolchain.toml`)
- Docker, tylko do testów wielopeerowych opartych o compose

### Instalacja i uruchomienie

```bash
pnpm install
pnpm dev:all
```

Domyślnie uruchamia to:

- backend API pod `http://localhost:46815`
- web UI pod `http://localhost:3000`

Jeśli potrzebujesz uruchomić każdą część osobno:

```bash
pnpm dev:backend
pnpm dev:web
```

Dla dwóch lokalnych peerów bez Dockera:

```bash
pnpm dev:peer1
pnpm dev:peer2
```

`dev:peer1` używa portu web `3000`, portu backendu `46815` i `.data/iroh-peer1`. `dev:peer2` używa portu web `3002`, portu backendu `46817` i `.data/iroh-peer2`.

## Komendy deweloperskie

```bash
# Build web i backend
pnpm build

# Build tylko jednej strony
pnpm build:web
pnpm build:backend

# Testy backendu
pnpm test:backend

# Testy jednostkowe i integracyjne frontendu
pnpm test:frontend:unit
pnpm test:frontend:integration

# Pełny frontend test chain, w tym Playwright
pnpm test:frontend

# Główny lokalny workflow E2E
pnpm test:e2e

# Sprawdzenia zgodne z CI
pnpm test:ci

# Formatowanie i linting
pnpm format:check
pnpm lint
```

Wygenerowane artefakty OpenAPI są wersjonowane w repo i sprawdzane przez CI:

```bash
pnpm generate:openapi
pnpm check:openapi:generated
```

## Test wielopeerowy przez Docker Compose

Stack compose uruchamia dwa odizolowane peery w sieci bridge z osobnymi kontenerami backendu i weba.

```bash
docker compose up --build --wait -d
pnpm test:e2e:compose
docker compose down -v
```

Domyślne porty compose celowo omijają zwykłe porty developerskie:

| Usługa | Port kontenera | Port hosta |
| --- | --- | --- |
| peer-1 web | 3000 | 13000 |
| peer-2 web | 3002 | 13002 |
| peer-1 backend | 46815 | 13815 |
| peer-2 backend | 46817 | 13817 |

Możesz nadpisać je przez `PEER1_WEB_PORT`, `PEER2_WEB_PORT`, `PEER1_BACKEND_PORT` i `PEER2_BACKEND_PORT`. Szczegóły dotyczące hosta/devcontainera są w `compose-e2e.env` oraz `docs/07-testing-strategy.md`.

## Struktura repozytorium

```text
.
├── packages/
│   ├── backend/              # Backend Rust: Iroh, axum, SQLite, Cedar
│   │   ├── src/
│   │   │   ├── domain/       # zdarzenia, reducery, polityki, zaproszenia do Space
│   │   │   ├── fs/           # watcher'y systemu plików i walidacja ścieżek
│   │   │   ├── handlers/     # handlery HTTP pogrupowane według obszaru API
│   │   │   ├── protocol/     # ALPN protokół roszczenia entitlementów
│   │   │   ├── services/     # usługi orkiestracji peerów i synchronizacji
│   │   │   ├── store/        # SQLite store'y i cache projekcji
│   │   │   ├── sync/         # lifecycle read-sync i postęp
│   │   │   └── lib.rs        # kompozycja aplikacji i rejestracja tras
│   │   ├── tests/            # integracyjne i E2E testy backendu
│   │   └── README.md         # dokumentacja specyficzna dla backendu
│   └── web/                  # frontend Ripple/TSRX i serwer proxy Node
│       ├── src/client/       # UI, hooki, klient REST, wygenerowane typy OpenAPI
│       └── src/server.mts    # serwer statyczny i proxy /api
├── docs/                     # dokumentacja dla współtwórców i procesów
├── specs/                    # żywe specyfikacje aktualnego zachowania
├── requirements/             # backlog user stories i dashboard SPDD
├── spdd/                     # prompt'y, analizy i artefakty review SPDD
├── tests/                    # wsparcie E2E dla Node/Vitest
└── test_search_ui*.spec.ts   # specyfikacje Playwright browser E2E
```

## Model działania

Space jest podstawową jednostką współdzielenia. Oparty jest na przestrzeni nazw dokumentów Iroh, ma stabilną tożsamość kryptograficzną, trzyma metadane w dokumencie i przechowuje lokalny root systemu plików prywatnie w lokalnym stanie SQLite.

Space'y z uprawnieniami Write najpierw uruchamiają watcher systemu plików, a dopiero potem read-sync po zakończeniu początkowej linii bazowej watchera. Dzięki temu read-sync nie pobiera ponownie plików, które już istnieją lokalnie. Space'y tylko do odczytu pomijają watchera i uruchamiają read-sync bezpośrednio.

Sync używa Iroh docs do metadanych i Iroh blobs do zawartości. Błędy dla poszczególnych plików są zapisywane jako konflikty, dzięki czemu pętla sync może kontynuować obsługę innych plików. Konflikty są udostępniane przez `GET /api/shareConflicts?shareId=...` i pokazywane w web UI.

Ticketi i zaufanie peerów są event-sourced. Wystawione ticketi, entitlements, uprawnienia peerów i revokacje są dopisywane jako zdarzenia i materializowane do cache'y projekcji. Polityki Cedar oceniają ograniczenia ticketów i entitlementów, w tym okresowe egzekwowanie wygaśnięcia.

## HTTP API

Backend udostępnia endpointy REST na `BACKEND_STATS_PORT` i wystawia OpenAPI pod `/api/openapi.json`. Serwer web proxy'uje każde żądanie `/api/*` do backendu.

Główne grupy endpointów:

| Obszar | Endpointy |
| --- | --- |
| System | `GET /api/openapi.json`, `GET /api/nodeInfo`, `GET /api/mounts`, `GET /api/activity` |
| Space'y | `GET /api/sharesList`, `POST /api/shareCreate`, `POST /api/shareRemove`, `GET /api/shareSyncProgress`, `GET /api/shareConflicts`, `POST /api/validatePath` |
| Zaproszenia | `POST /api/invites/create`, `GET /api/invites/list`, `POST /api/invites/redeem` |
| Ticketi | `GET /api/tickets/issued`, `GET /api/tickets/joined`, `POST /api/tickets/revoke`, `POST /api/tickets/constraints` |
| Entitlements | `GET /api/entitlements`, `POST /api/entitlements/revoke` |
| Peery | `GET /api/peers`, `POST /api/peers/grant`, `POST /api/peers/revoke`, `POST /api/peers/revokeShare`, `GET /api/sharePeers` |

Legacy routes `share-ticket` i `share-join` są zachowane tylko do celowanych testów przez `with_legacy_share_routes`; publiczny flow zaproszeń używa `/api/invites/*`.

## Zmienne środowiskowe

### Backend

| Zmienna | Domyślnie | Cel |
| --- | --- | --- |
| `BACKEND_STATS_PORT` | `46815` | Port HTTP API dla `backend-rs` |
| `IROH_DATA_DIR` | `.data/iroh` | Katalog stanu backendu dla danych Iroh i SQLite |
| `IROH_PEER_WHITELIST` | tryb open | Ustaw `strict`, aby odrzucać niewylistowane peery ALPN |
| `RUST_LOG` | `info` w compose | Filtr tracingu Rust |
| `SYNC_LOOP_INTERVAL_SECS` | `3` | Interwał głównej pętli sync |
| `SYNC_PROGRESS_THROTTLE_MS` | `750` | Minimalny odstęp między aktualizacjami postępu |
| `AUTH_ENFORCEMENT_INTERVAL_SECS` | `10` | Okres egzekwowania wygaśnięcia entitlementów |
| `SHARE_IMPORT_TIMEOUT_SECS` | `10` | Timeout importu dokumentu przy odbieraniu zaproszenia |
| `SHARE_MANIFEST_TIMEOUT_SECS` | `2` | Timeout dla jednej próby pobrania manifestu |
| `SHARE_MANIFEST_MAX_ATTEMPTS` | `50` | Maksymalna liczba prób pobrania manifestu |
| `STORE_MAX_ACTIVITY_EVENTS` | `200` | Limit pamięciowy eventów aktywności |
| `STORE_SNAPSHOT_THRESHOLD` | `100` | Liczba eventów przed snapshotem projekcji |
| `MIRROR_CURSOR_BATCH_SIZE` | `2048` | Rozmiar strony kursora mirrorowania |

### Web

| Zmienna | Domyślnie w skryptach | Cel |
| --- | --- | --- |
| `WEB_PORT` | `3000` | Port serwera web |
| `BACKEND_STATS_PORT` | `46815` | Port API backendu używany przez proxy |
| `NODE_ENV` | unset | Używa `.env.test` przy `test`, w przeciwnym razie `.env.local`, jeśli `WEB_PORT` nie jest już ustawione |

## Mapa dokumentacji

- `packages/backend/README.md` - szczegóły backendu i API.
- `docs/07-testing-strategy.md` - aktualne poziomy testów, porty i workflow compose.
- `docs/06-openapi-frontend-discovery.md` - generowanie i wykrywanie OpenAPI.
- `specs/` - żywe specyfikacje dla tożsamości Space, syncu, autoryzacji, ticketów, zachowania watchera, UI i infrastruktury web.
- `requirements/README.md` - wygenerowany dashboard backlogu.
- `spdd/` - artefakty procesu SPDD, prompt'y, review i analizy.
