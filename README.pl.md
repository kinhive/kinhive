# Kinhive

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/banner-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/banner-light.png">
    <img src="docs/assets/readme/banner-light.png" alt="Kinhive" width="820">
  </picture>
</p>

[![CI](https://github.com/kinhive/kinhive/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/kinhive/kinhive/actions/workflows/ci.yml) [![CodeQL](https://github.com/kinhive/kinhive/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/kinhive/kinhive/actions/workflows/codeql.yml) [![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-blue.svg)](LICENSE) [![GHCR: public images](https://img.shields.io/badge/ghcr.io-public%20images-blue.svg?logo=docker)](https://github.com/orgs/kinhive/packages)

**Udostępnij folder ludziom, których wybierzesz — kopie trzymają ich urządzenia, nie chmura.**

Kinhive udostępnia foldery bezpośrednio między komputerami, w modelu peer-to-peer. Publikujesz folder, wysyłasz link z zaproszeniem wybranym osobom, a ich urządzenia trzymają kopie. Pliki idą wprost między maszynami; nie ma konta w chmurze ani centralnego serwera pośredniczącego.

> Wersja angielska / English version: [README.md](README.md)

## Status

Kinhive jest **przed wersją 1.0 (pre-v1.0)**, rozwijany otwarcie. Przy każdej funkcji niżej jest napisane, gdzie jest dziś.

| Co                                                                                                                    | Status      |
| --------------------------------------------------------------------------------------------------------------------- | ----------- |
| Owned Spaces — żywy folder dzielony z małą grupą: zaproszenia, dostęp tylko do odczytu lub edycji, odbieranie dostępu | Działa dziś |
| Holdery pull-only — peer trzyma i serwuje kopię, nie dostając dostępu do czytania                                     | W trakcie   |
| Frozen Spaces — opublikuj folder raz; holderzy trzymają go przy życiu i nikt nie może go zmienić                      | Planowane   |

## Zobacz w akcji

![Udostępnianie folderu: właściciel tworzy link z zaproszeniem, drugie urządzenie dołącza, pliki się pojawiają](docs/assets/readme/demo.gif)

## Co robi Kinhive

Kinhive ma dwa rodzaje wspólnego folderu, nazywane **Spaces**. Główna idea to frozen Space: folder opublikowany raz, trzymany przy życiu przez osoby, które dostały kopię. Owned Space to wariant „na żywo" dla małej grupy.

|                          | Frozen Space                                                              | Owned Space                                                                      |
| ------------------------ | ------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Co to jest               | Folder opublikowany raz jako stały snapshot — treść nigdy się nie zmienia | Żywy folder, który ciągle synchronizuje zmiany                                   |
| Kto go dostaje           | Osoby, którym dasz kopię przy publikacji; holder może podać ją dalej      | Osoby, które zaprosisz, jedna po drugiej                                         |
| Kto może go zmieniać     | Nikt                                                                      | Właściciel i edytorzy, którym właściciel pozwoli                                 |
| Kto trzyma go przy życiu | Jego holderzy — wydawca może odejść                                       | Węzeł właściciela i jego członkowie                                              |
| Odebranie dostępu        | Po publikacji żadne: brak wycofania, brak usunięcia                       | Możesz odebrać dostęp; kończy to przyszły dostęp, nie kopie już zsynchronizowane |
| Dziś                     | Planowane                                                                 | Działa dziś                                                                      |

- **Frozen Space (planowane).** Opublikuj folder raz, rozdaj kopie wybranym osobom, a treść zostaje dokładnie taka, jaka była. Każdy holder jest równorzędnym seedem: jeśli maszyna wydawcy zniknie, pozostali serwują dalej. Kształtem przypomina torrenta — po wypuszczeniu nie ma wyłącznika — z jedną różnicą: to, kto może go dostać, wybiera się zaproszeniem, a nie publicznym linkiem.
- **Owned Space (działa dziś).** Żywy folder dla małej grupy: zmiany pojawiają się na pozostałych urządzeniach na bieżąco, a właściciel decyduje, kto czyta, a kto może też edytować. To wspólne pliki, nie edytor kooperacyjny — nie ma narzędzi do pracy jak w Google Docs, komentarzy ani pluginów (ani dziś, ani w planach).

## Zamiast czego — i czego nie robi

Kinhive nie jest lepszym narzędziem do każdego zadania. Oto gdzie każde z alternatyw wygrywa, a gdzie pasuje Kinhive.

| Zamiast                         | Co robi lepiej                                                                                | Gdzie zamiast tego pasuje Kinhive                                                                                                                                                                       |
| ------------------------------- | --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dropbox, Google Drive, OneDrive | Hostowany storage dostępny zewsząd, aplikacje mobilne i desktopowe, historia plików, wsparcie | Brak konta w chmurze i hostowanej kopii: pliki trzymają Twoje urządzenia i osoby, które zaprosisz. Brak aplikacji mobilnych, brak supportu.                                                             |
| Syncthing                       | Dojrzały, wieloplatformowy (z telefonami), automatyczne odkrywanie, aktywna społeczność       | Spaces z uprawnieniami: zapraszaj osoby, które nie są Twoimi urządzeniami, wybieraj podgląd lub edycję, odbieraj dostęp. Do zwykłej synchronizacji własnych maszyn Syncthing jest bardziej dopracowany. |
| Nextcloud                       | Pełna self-hosted chmura: konta, kalendarze, kontakty, edycja dokumentów, pluginy             | Niczego nie trzeba postawić na serwerze i nie ma kont użytkowników; pliki żyją na urządzeniach, które je trzymają. Brak pakietu biurowego, kalendarzy i pluginów.                                       |
| BitTorrent                      | Publiczna dystrybucja w ogromnej skali — każdy z torrentem lub linkiem magnet może pobierać   | Prywatnie z założenia: Spaces tylko na zaproszenie, z dostępem per Space. Frozen Space ma kształt torrenta (holderzy trzymają go przy życiu, brak wyłącznika), ale tylko dla wybranych osób.            |

## Jak to działa

### Urządzenia łączą się bezpośrednio

```mermaid
flowchart LR
    A["Twoje urządzenie<br/>publikuje folder"] <-->|"bezpośrednio, szyfrowane"| B["Laptop znajomego<br/>trzyma kopię"]
    A <-->|"bezpośrednio, szyfrowane"| C["NAS znajomego<br/>trzyma kopię"]
    B <-->|"bezpośrednio, szyfrowane"| C
```

Każda kopia Kinhive jest peerem. Peery łączą się ze sobą bezpośrednio i wymieniają pliki bez wysyłania ich do centralnej usługi. Gdy sieć blokuje bezpośrednie połączenie, relay Iroh przekazuje zaszyfrowane pakiety dalej — relay nie może ich odczytać. Połączenia są szyfrowane end-to-end (QUIC/TLS przez Iroh), a każdy peer ma własny klucz: nie ma nazw użytkownika, haseł ani kont.

### Link z zaproszeniem jest drzwiami

```mermaid
sequenceDiagram
    actor O as Właściciel
    participant N1 as Urządzenie właściciela
    participant N2 as Urządzenie znajomego
    O->>N1: Udostępnij folder
    N1-->>O: Link z zaproszeniem (kinhive1_…)
    O->>N2: Wyślij link dowolnym czatem
    N2->>N1: Odbierz zaproszenie i wybierz folder
    N1-->>N2: Pliki synchronizują się bezpośrednio
```

Żeby udostępnić Space, tworzysz link z zaproszeniem i przekazujesz go wybranej osobie, jak chcesz. Ona wkleja go do Kinhive, wybiera lokalny folder i Space zaczyna się synchronizować. Każdy Space ma własny sekret i własne zasady: dostęp do jednego nic nie mówi o innym, a link wysłany jednej osobie daje tylko to, co dla niego wybrałeś.

### Kto za co odpowiada

- **Właściciel** — osoba, do której należy owned Space. Rozdaje dostęp i może go odebrać.
- **Członek** — osoba zaproszona do czytania (lub edycji, jeśli wolno). Członek serwuje dalej bajty, które już trzyma.
- **Holder pull-only (w trakcie)** — peer, który trzyma kopię i serwuje ją dalej, żeby treść była dostępna, nie dostając dostępu do czytania.

## Wypróbuj

Nie ma jeszcze instalatora jednym kliknięciem; węzeł działa w Dockerze na komputerze albo małym serwerze — maszyna z około 1 GB pamięci to cel konstrukcyjny. Jeśli ktoś Cię zaprosił, zajrzyj do [szybkiego startu dla dołączającego](docs/12-joiner-quickstart.md): od niczego do zsynchronizowanego folderu. Żeby postawić własny węzeł, zacznij od dokumentacji wdrożenia: [docs/10-deployment.md](docs/10-deployment.md).

## Dla deweloperów

Kinhive jest otwartoźródłowy na licencji **AGPL-3.0-only**, napisany w Rustcie (axum, Iroh, SQLite) z interfejsem web w TypeScript. Zacznij od [CONTRIBUTING.md](CONTRIBUTING.md); [przewodnik techniczny](docs/14-technical-guide.md) opisuje możliwości, komendy deweloperskie, model runtime'u, HTTP API i konfigurację. Żywe specyfikacje są w `specs/`, zapisy projektowe w `spdd/`, a praca jest śledzona w [GitHub issues](https://github.com/kinhive/kinhive/issues).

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
- `docs/14-technical-guide.md` — możliwości, komendy deweloperskie, model runtime'u, HTTP API i konfiguracja.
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
