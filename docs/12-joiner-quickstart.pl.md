# Szybki start dla dołączającego

Od „nic nie jest zainstalowane” do Space zsynchronizowanego lokalnie, a potem pomiar
synchronizacji i raport z tego, co widziałeś. Ten przewodnik jest dla osoby, którą właściciel
zaprosił — czyli dla **dołączającego**. Potrzebuje Dockera i niczego więcej: żadnego klonu
repozytorium, żadnego Rusta, żadnego Node'a.

> Wersja angielska / English version: [12-joiner-quickstart.md](12-joiner-quickstart.md)

Strona właściciela jest poza zakresem. Wdrożenia właściciela opisują `10-deployment.md` (VPS) i
`11-synology-deployment.md` (NAS); ten dokument dotyczy wyłącznie maszyny dołączającego.

## Spis treści

- [Czego potrzebujesz](#czego-potrzebujesz)
- [Pobranie obrazów](#pobranie-obrazów)
- [Plik compose dla dołączającego](#plik-compose-dla-dołączającego)
- [Pierwsze uruchomienie i token administratora](#pierwsze-uruchomienie-i-token-administratora)
- [Dołączenie do Space](#dołączenie-do-space)
- [Synchronizacja selektywna](#synchronizacja-selektywna)
- [Weryfikacja synchronizacji](#weryfikacja-synchronizacji)
- [Pomiar synchronizacji](#pomiar-synchronizacji)
- [Raport](#raport)
- [Rozwiązywanie problemów](#rozwiązywanie-problemów)

## Czego potrzebujesz

- Docker Engine z wtyczką Compose (`docker compose version`), na Linuksie, macOS albo Windows.
  Ten przewodnik jest napisany dla maszyny, którą sam posiadasz i której używasz bezpośrednio —
  laptopa albo desktopu.
- Wolnego miejsca na **dwie** kopie synchronizowanej zawartości: pliki zmirrorowane oraz własny
  store blobów backendu, który trzyma pobraną treść. Zakładaj mniej więcej dwa razy tyle, ile
  zajmuje Space — albo dwa razy tyle, ile zajmuje **wybrany podzbiór**, jeśli filtrujesz pobieranie
  (patrz [Synchronizacja selektywna](#synchronizacja-selektywna)). Oba obrazy kontenerów zajmują
  razem około 0,7 GB.
- Stringa zaproszenia od właściciela. Zaczyna się od `kinhive1_` i jest jedną długą linią.
- Dostępu do obrazów kontenerów — patrz następna sekcja. Konto GitHub i klon repozytorium to
  **nie** to samo co dostęp do obrazów.

Komendy poniżej zostały wykonane od początku do końca na Linuksie z Docker Engine. Sam plik
compose nie używa niczego specyficznego dla platformy — zwykła sieć mostkowa, żadnych przypiętych
podsieci — więc oczekuje się, że zadziała też pod Docker Desktop na macOS i Windows, ale to nie
zostało zmierzone. Tam, gdzie komenda jest specyficzna dla GNU (`sha256sum`, `du -sb`), obok
podano odpowiednik dla macOS.

Zacznij od **małego** Space. Pierwsze przejście na dużym opublikowanym drzewie nie nauczy Cię
niczego, czego nie da się nauczyć na folderze z kilkoma plikami, a każdy błąd robi się kosztowny.
Poproś właściciela o mały Space na pierwsze podejście, potwierdź, że cały przepływ działa, i
dopiero potem skieruj ten sam węzeł na coś większego.

## Pobranie obrazów

Kinhive jest dostarczany jako dwa obrazy kontenerów:

- `ghcr.io/kinhive/kinhive-backend:latest` — węzeł: endpoint Iroh, HTTP API, store'y.
- `ghcr.io/kinhive/kinhive-web:latest` — interfejs web i proxy `/api` przed węzłem.

**Warunek dostępu.** Obrazy leżą w GitHub Container Registry. Dopóki właściciel nie powiedział Ci,
że pakiety są publiczne, są prywatne, a ich pobranie wymaga konta GitHub z przyznanym dostępem do
odczytu obu pakietów oraz zalogowania do rejestru:

1. Poproś właściciela o przyznanie Twojemu kontu GitHub dostępu do odczytu pakietów
   `kinhive-backend` i `kinhive-web`.
2. Utwórz **klasyczny** personal access token z zakresem `read:packages`. Do pobierania nic
   więcej nie jest potrzebne.
3. Zaloguj się raz na maszynie, która będzie uruchamiać stos:

```bash
docker login ghcr.io -u <your-github-username>
# paste the token when prompted for a password
```

Publiczne repozytorium **nie** czyni swoich pakietów publicznymi. Widoczność pakietu to osobne
ustawienie, które właściciel przełącza dla każdego pakietu z osobna, i jest jednokierunkowe —
więc „repozytorium jest publiczne” nie jest powodem, by oczekiwać, że anonimowe pobranie zadziała.
Jeśli pobranie odpowiada `denied` albo `unauthorized`, brakującym elementem jest przyznany dostęp
albo logowanie powyżej, a nie nazwa obrazu.

Pobierz oba obrazy jawnie, żeby błąd ujawnił się, zanim cokolwiek innego się uruchomi:

```bash
docker pull ghcr.io/kinhive/kinhive-backend:latest
docker pull ghcr.io/kinhive/kinhive-web:latest
```

## Plik compose dla dołączającego

Produkcyjny plik compose w repozytorium jest napisany dla VPS-a za proxy perymetrowym: przypina
podsieci IPv6 na własnej sieci mostkowej i oczekuje Caddy'ego przed portem web. Docker Desktop na
macOS i Windows może odmówić uruchomienia takiej sieci, a żaden z elementów perymetru nie jest
potrzebny na maszynie, której używasz tylko Ty.

Utwórz jeden katalog na stos i umieść w nim ten plik jako `docker-compose.yml`. Jest
samowystarczalny: zwykła sieć mostkowa, żadnych przypiętych podsieci, żadnego przypinania IPv6,
żadnego proxy.

```yaml
services:
  backend:
    image: ghcr.io/kinhive/kinhive-backend:latest
    restart: unless-stopped
    # The image's non-zero uid (65532). Either give ./data and ./sync to that uid,
    # or run as yourself by setting KINHIVE_BACKEND_UID=$(id -u) in .env.
    user: ${KINHIVE_BACKEND_UID:-65532}
    security_opt:
      - no-new-privileges=true
    cap_drop:
      - ALL
    pids_limit: 256
    ports:
      # UDP, published 1:1. This is the sync plane: peers reach this node on it.
      - "20123:20123/udp"
    environment:
      IROH_DATA_DIR: /data/iroh
      IROH_BIND_PORT: "20123"
      BACKEND_STATS_PORT: "46815"
      # `::` is dual-stack inside the container network, so the web container
      # reaches the API by service name. The port is never published.
      BACKEND_STATS_HOST: "::"
      RUST_LOG: info
    volumes:
      # The node's own state: identity, event store, blob store. Back this up.
      - ./data:/data/iroh
      # Where joined Spaces land. Must be writable.
      - ./sync:/sync
    healthcheck:
      test: ["CMD", "/usr/local/bin/health-probe"]
      interval: 30s
      timeout: 3s
      retries: 3
      start_period: 10s

  web:
    image: ghcr.io/kinhive/kinhive-web:latest
    restart: unless-stopped
    security_opt:
      - no-new-privileges=true
    cap_drop:
      - ALL
    pids_limit: 256
    ports:
      # Loopback only: the UI is for this machine.
      - "127.0.0.1:3000:3000/tcp"
    environment:
      WEB_HOST: 0.0.0.0
      WEB_PORT: "3000"
      BACKEND_STATS_HOST: backend
      BACKEND_STATS_PORT: "46815"
    depends_on:
      backend:
        condition: service_healthy
    healthcheck:
      test:
        [
          "CMD",
          "/nodejs/bin/node",
          "-e",
          "fetch('http://127.0.0.1:3000/api/nodeInfo').then(r=>process.exit(r.status===401?0:1)).catch(()=>process.exit(1))",
        ]
      interval: 30s
      timeout: 3s
      retries: 3
      start_period: 10s
```

Utwórz oba katalogi przed pierwszym uruchomieniem i zdecyduj, który uid może do nich pisać:

```bash
mkdir -p data sync
# Albo uruchom backend jako siebie — oba katalogi są wtedy już Twoje:
echo "KINHIVE_BACKEND_UID=$(id -u)" >> .env
# …albo zostaw uid obrazu 65532 i oddaj mu katalogi (hosty linuksowe):
sudo chown -R 65532 data sync
```

Muszą istnieć wcześniej. Docker sam tworzy brakujące źródło bind-mountu, ale tworzy je jako
`root` i wtedy ani Ty, ani kontener nie możecie do niego pisać — a tego właśnie wymaga dołączenie.
Obraz backendu działa jako uid 65532, o ile `KINHIVE_BACKEND_UID` nie mówi inaczej, a ten uid to
jedyna tożsamość kontenera: nie dziedziczy grup Twojego konta.

| Ścieżka  | Co zawiera                                                         |
| -------- | ------------------------------------------------------------------ |
| `./data` | Tożsamość węzła, event store, store blobów i token administratora. |
| `./sync` | Dołączone Space, po jednym podkatalogu na Space.                   |

`./data` to węzeł. Jego `secret.key` to tożsamość, po której peery znają ten węzeł, a
`admin.token` to poświadczenie, o które pyta UI. Kopiuj katalog jako jedną całość, jeśli robisz
kopię zapasową; odtworzony `secret.key` zachowuje tę samą tożsamość węzła, a tickety i granty są
z nią związane.

`./sync` musi być zapisywalny przez uid, jako który działa kontener. Dołączony Space jest
**kopią** — nie edytujesz plików właściciela i nic, co tu zrobisz, nie zmienia tego, co widzi
właściciel. Zsynchronizowane pliki są zapisywane z uprawnieniami `0644` pod tym uid: przy
obrazowym 65532 nie są Twoje, więc możesz je czytać i sumować kontrolnie bez `sudo`, ale nie
możesz ich edytować w miejscu; uruchomiony jako Ty — są Twoje, a edycja zmienia tylko Twój mirror,
nigdy kopię właściciela.

### Dostęp do UI z innej maszyny

Plik compose powyżej publikuje port web na `127.0.0.1`, co jest właściwym domyślnym ustawieniem
dla czytelnika, dla którego ten przewodnik jest napisany: Ciebie, na maszynie uruchamiającej stos,
otwierającego `http://127.0.0.1:3000`. Nic spoza tej maszyny nie dosięgnie UI.

Jeśli musisz otworzyć UI z innej maszyny w swojej sieci, zmień tę jedną linię tak, by publikowała
na wszystkich interfejsach:

```yaml
ports:
  - "3000:3000/tcp"
```

Zrozum, co to odsłania, zanim to zrobisz: UI jest wtedy osiągalny dla wszystkiego, co potrafi
trasować do Twojej maszyny, a jedyną rzeczą przed nim jest token administratora. Nie rób tego w
sieci, której nie kontrolujesz, i nie wystawiaj portu do internetu — węzeł dołączającego jest
klientem i w tym układzie nie ma proxy perymetrowego. Tunel SSH do portu loopback jest
bezpieczniejszym sposobem dostania się do UI zdalnej maszyny.

### Port UDP

`20123/udp` to płaszczyzna synchronizacji. Jest publikowany 1:1, bo peery łączą się z tym węzłem
właśnie na nim, a przypięty port jest tym, co pozwala im to robić bez hole punchingu. Zmień numer,
jeśli koliduje z czymś na Twojej maszynie — zmień go w **obu** miejscach, we wpisie `ports` i w
`IROH_BIND_PORT`, inaczej węzeł będzie nasłuchiwał na jednym porcie, a nic nie dotrze do niego na
drugim.

Na maszynie za routerem ten port nie wymaga przekierowania, żeby **dołączyć** do Space:
dołączający łączy się wychodząco do właściciela i połączenie powstaje w tym kierunku.
Przekierowanie po stronie właściciela jest tym, co czyni ścieżkę bezpośrednią; patrz
[Pomiar synchronizacji](#pomiar-synchronizacji).

## Pierwsze uruchomienie i token administratora

Uruchom stos i poczekaj, aż obie usługi zgłoszą stan healthy:

```bash
docker compose up -d
docker compose ps
```

Pierwsze uruchomienie generuje tożsamość węzła i token administratora. Każda trasa `/api/*`
wymaga tego tokena jako `Authorization: Bearer <token>`, a UI pyta o niego, zanim cokolwiek
pokaże.

Oba obrazy są distroless — backend zawiera binarkę węzła i sondę zdrowia, web serwer środowisko
`node` i zbudowany bundle, a żaden nie ma shella, `cat` ani `ls`. Token odczytaj więc z kontenera,
nie przez `docker compose exec`:

```bash
docker compose cp backend:/data/iroh/admin.token ./admin.token
cat ./admin.token
```

`docker compose cp` działa po stronie demona i zapisuje kopię jako Twój użytkownik, więc działa
niezależnie od własności pliku w kontenerze. `./data/admin.token` ma uprawnienia `0600` i należy do
uid, jako który działa kontener: przy obrazowym 65532 zwykłe `cat ./data/admin.token` odpowiada
_permission denied_, a `sudo cat ./data/admin.token` to sposób na odczyt w miejscu; gdy kontener
działa jako Ty, plik jest Twój i zwykłe `cat` wystarcza.

To token **węzła, który właśnie uruchomiłeś**. To nie jest token właściciela i token właściciela
tu nie zadziała — każdy węzeł ma własny. Wklej go w bramkę tokena w UI, a konsola się otworzy.

Token jest równoważny pełnej kontroli nad tym węzłem: kto go ma, może tworzyć Space, wystawiać
zaproszenia i przyznawać zaufanie. Traktuj go jak hasło. Aby przypiąć własną wartość zamiast
wygenerowanej, ustaw `BACKEND_ADMIN_TOKEN` w `environment` backendu przed pierwszym
uruchomieniem.

Potwierdź, że stos faktycznie serwuje, zanim pójdziesz dalej:

```bash
# 401 = the proxy reaches the backend and the token gate is on. That is the healthy answer.
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:3000/api/nodeInfo
```

## Dołączenie do Space

Otwórz `http://127.0.0.1:3000`, odblokuj tokenem i wybierz **Dodaj z linku** (osiągalne też z
palety poleceń). Formularz pyta o dwie rzeczy:

- **Link zaproszenia** — string `kinhive1_…` od właściciela, wklejony w całości. To jedna linia;
  upewnij się, że nic się nie zawinęło ani nie ucięło po drodze.
- **Folder na tym urządzeniu** — gdzie ma wylądować kopia, jako ścieżka **wewnątrz kontenera**. Z
  plikiem compose powyżej katalog hosta `./sync` to `/sync` w kontenerze, więc Space dołączony do
  `/sync/<nazwa>` pojawia się na hoście w `./sync/<nazwa>`.

Cel musi być zapisywalny. Ścieżka na mountcie tylko do odczytu jest odrzucana, zanim cokolwiek
zostanie pobrane, z komunikatem nazywającym mount. Utwórz katalog, jeśli chcesz konkretną nazwę:

```bash
mkdir -p ./sync/from-owner
```

i dołącz do `/sync/from-owner`.

Formularz powie Ci jeszcze dwie rzeczy, jeśli będą miały zastosowanie:

- Jeśli zaproszenie niesie termin ważności linku, formularz go pokaże. Wygasły link jest
  odrzucany przez właściciela i żadne lokalne ustawienie go nie ożywi — poproś o nowy.
- Dołączenie bez ścieżki docelowej kończy się sukcesem i zapisuje Space, ale nic nie jest
  pobierane i nie ma postępu synchronizacji do obserwowania. Zawsze podawaj cel.

## Synchronizacja selektywna

Gdy opublikowany Space ma setki gigabajtów, a potrzebujesz tylko jego części, umieść plik
`.kinhive-select` w **katalogu głównym** folderu docelowego (`./sync/from-owner/.kinhive-select` na
hoście, gdy dołączasz do `/sync/from-owner`). **Nie** nazywaj go `.kinhiveignore` —
`.kinhiveignore` oznacza „nie publikuj” w folderze źródłowym, natomiast `.kinhive-select` oznacza
„nie pobieraj” w mirrorze.

### Szacowanie miejsca na dysku przed dołączeniem

Zapisz `.kinhive-select` **zanim** wyślesz formularz **Dodaj z linku**, aby już pierwszy cykl
synchronizacji zaplanował wyłącznie wybrany podzbiór:

```bash
mkdir -p ./sync/from-owner
cat > ./sync/from-owner/.kinhive-select <<'EOF'
# Mirroruj wszystko poza surowymi zrzutami z kamery i obrazami płyt
+ *
- *.iso
- raw/
EOF
```

Ścieżki wykluczone przez selekcję wnoszą **0 bajtów** do wstępnej kontroli miejsca na dysku i nigdy
nie trafiają do `./data/blobs`. Miejsce szacuj na podstawie **wybranych** plików, nie całego Space:

- Gdy `./data` i `./sync` leżą na **tym samym systemie plików** (domyślny układ z plikiem compose
  powyżej), zarezerwuj mniej więcej **2× rozmiar wybranego podzbioru** — jedną kopię w
  `./data/blobs` oraz jedną kopię zmirrorowaną pod `./sync/from-owner` (plus jednorazowo ~0,7 GB na
  oba obrazy kontenerów).
- Gdy `./data` i `./sync` leżą na **osobnych systemach plików** (np. `./data` na wewnętrznym SSD, a
  `./sync` na dysku zewnętrznym), każdy z nich potrzebuje mniej więcej **1× rozmiar wybranego
  podzbioru**.

Jeśli wybrany podzbiór nadal przekracza wolne miejsce na którymś z systemów plików, cykl zatrzymuje
się przed pobraniem pierwszego bloba i raportuje w `shareSyncProgress` zarówno wymaganą, jak i
dostępną liczbę bajtów.

### Składnia i obsługiwane wzorce

`.kinhive-select` to lista wyboru: jedna reguła na linię, `+ ścieżka` pobiera, `- ścieżka` nie
pobiera.

```gitignore
+ photos/
+ docs/a.pdf
- photos/raw/
```

- `+` wskazujące **katalog** działa rekurencyjnie i otwarcie: obejmuje wszystko poniżej, także pliki
  opublikowane później. To jest to, czego chcesz dla folderu, który wciąż rośnie.
- `+` wskazujące **plik** jest dokładne: plik opublikowany obok niego _nie_ zostanie pobrany. To jest
  to, czego chcesz dla ręcznie wybranego zestawu.
- Wygrywa reguła **najbardziej szczegółowa** — więcej segmentów ścieżki bije mniej, a przy remisie
  wygrywa reguła późniejsza. Żaden katalog nie przycina poddrzewa, więc `- photos/raw/` wycina jeden
  podkatalog z `+ photos/`, a późniejsze `+` przywraca poddrzewo.
- Ścieżka, której nie nazywa żadna reguła, **nie** jest pobierana.
- Plik, którego nie da się sparsować, nie pobiera **nic** (nigdy nie cofa się do całego Space),
  a komunikat wskazuje numer błędnej linii. Brak pliku oznacza mirror całego Space, a plik pusty —
  brak pobierania.

Puste linie i komentarze zaczynające się od `#` są pomijane. Linia reguły musi zaczynać się od `+`
lub `-`; wszystko inne jest błędem parsowania. Nieescapowane końcowe spacje są obcinane, `\ `
zachowuje jedną, a `\` wewnątrz ścieżki reguły escapuje następny znak.

Ścieżki są dopasowywane do ścieżek względnych Space rozdzielanych znakami `/`, a ścieżka reguły
używa globów gitignore:

- Wzorzec **bez** `/` (np. `*.iso`) dopasowuje nazwę na dowolnej głębokości katalogów.
- Początkowy lub wewnętrzny `/` (np. `/archive` albo `2024/*.tar`) zakotwicza wzorzec w katalogu
  głównym Space.
- `*` dopasowuje w obrębie jednego segmentu ścieżki, `?` dopasowuje pojedynczy znak, `[abc]` /
  `[a-z]` / `[!0-9]` / `[^0-9]` dopasowują klasy znaków, a `**` obejmuje zero lub więcej poziomów
  katalogów (`docs/**/*.tmp`).
- Końcowy `/` (np. `photos/`) nazywa katalog, więc reguła obejmuje całe jego poddrzewo.

Węzeł udostępnia ten plik przez `GET`/`PUT /api/shares/<space-id>/selection`, które raportuje każdą
regułę wraz z tym, co obecnie dopasowuje, oraz efekt zmiany. W przeglądarkowym UI otwórz panel
**Szczegóły folderu** → **Wybór do pobrania** dla danego Space, aby przełączać ścieżki w
interaktywnym drzewie folderów i plików, edytować zsynchronizowany **Plik wyboru** i zapisać
zmiany przyciskiem **Zapisz wybór**.

Aby pobrać **tylko** jeden podfolder z ogromnego Space, wystarczy jedna reguła:

```gitignore
+ projects/2026/
```

### Co dzieje się ze ścieżkami wykluczonymi

Wykluczenie ścieżki ukrywa jej **bajty**, a nie jej **obecność**:

- Żaden blob nie jest pobierany do `./data/blobs` i żaden plik nie powstaje pod `./sync/from-owner`.
- Węzeł nadal synchronizuje dokument Space i zapisuje metadane każdej wykluczonej ścieżki
  (`relativePath`, `contentHash`, `lastSeenRevision`) ze statusem `available`. Jeśli widzisz ścieżkę
  na liście dostępnych, a pod `./sync/from-owner/<ścieżka>` nie ma pliku na dysku, jest to
  oczekiwany efekt działania `.kinhive-select`, a nie uszkodzone pobieranie.

Wszystkie ścieżki trzymane obecnie wyłącznie jako metadane wypiszesz poleceniem:

```bash
curl -s -H "Authorization: Bearer $(cat ./admin.token)" \
  "http://127.0.0.1:3000/api/shares/<space-id>/available"
```

### Zmiana selekcji później bez ponownego dołączania

Edytuj lub usuń `./sync/from-owner/.kinhive-select` bezpośrednio na hoście — **nie dołączaj ponownie
i nie restartuj kontenerów**. Katalog `./sync/from-owner` należy do Twojego użytkownika, więc plik
`.kinhive-select` utworzysz, zmienisz lub usuniesz bez `sudo`.

Pętla mirrora odczytu wykonuje cykl domyślnie co `3` sekundy (`SYNC_LOOP_INTERVAL_SECS`) i na
początku każdego cyklu wczytuje `.kinhive-select` na nowo po skrócie treści:

- **Poszerzenie selekcji** (dodanie reguły `+`, usunięcie wyjątku `-` lub usunięcie
  `.kinhive-select`) planuje wcześniej `available` ścieżki z lokalnego dokumentu przy następnym
  cyklu i pobiera je automatycznie — bez cofania kursorów i bez ponownego dołączania. (Jeśli w tym
  momencie żaden provider nie jest osiągalny, `shareSyncProgress` zgłasza `phase: error` i ponawia
  próbę w kolejnych cyklach po powrocie połączenia.)
- **Zawężenie selekcji** (dodanie reguły `-`) zatrzymuje przyszłe pobieranie i aktualizacje
  pasujących ścieżek, ale **pozostawia pliki już wcześniej zmirrorowane na dysku** bez zmian.

### Potwierdzenie efektu na dysku

Po utworzeniu lub edycji `.kinhive-select` wykonaj trzy sprawdzenia:

```bash
# 1. Cykl dotarł do fazy 'completed'
curl -s -H "Authorization: Bearer $(cat ./admin.token)" \
  "http://127.0.0.1:3000/api/shareSyncProgress?shareId=<space-id>"

# 2. Wykluczone ścieżki widnieją w /available (i znikają stamtąd po włączeniu do selekcji)
curl -s -H "Authorization: Bearer $(cat ./admin.token)" \
  "http://127.0.0.1:3000/api/shares/<space-id>/available"

# 3. Na dysku leżą wyłącznie wybrane pliki, a ./data/blobs odpowiada rozmiarowi selekcji
ls -la ./sync/from-owner
du -sh ./sync/from-owner ./data/blobs
```

### Zwalnianie zmirrorowanej ścieżki z dysku

Ścieżkę, którą już zmirrorowałeś, możesz usunąć z dysku bez wyrzucania jej z selekcji. Plik znika z
`./sync/from-owner`, ścieżka zachowuje swój hash treści i rewizję, a nic nie jest ponownie pobierane,
dopóki sam o to nie poprosisz:

```bash
curl -s -X POST -H "Authorization: Bearer *** ./admin.token)" \
  -H 'Content-Type: application/json' \
  -d '{"shareId":"<space-id>","relativePath":"photos/raw/big.cr3"}' \
  "http://127.0.0.1:3000/api/shareFreePath"
```

Odpowiedź podaje, ile dysku faktycznie zwolniono (`freedBytes`) oraz czy ten węzeł nadal trzyma treść
(`blobRetained`). Blob zostaje w `./data/blobs` — to lokalny cache pobierania tego węzła, więc
przywrócenie ścieżki nie kosztuje pobierania, dopóki tam jest. To konsekwencja per-węzeł tego, że
serwowanie jest domyślnie wyłączone, a nie obietnica, że inni peerzy mogą pobrać treść od ciebie.

Zwalnianie jest dostępne **wyłącznie na read mirror**. Space z prawem zapisu odrzuca wywołanie: jego
watcher publikuje tombstone dla ścieżki, która zniknęła z katalogu głównego, co usunęłoby plik u
właściciela i u każdego członka.

Przywróć ścieżkę przez:

```bash
curl -s -X POST -H "Authorization: Bearer *** ./admin.token)" \
  -H 'Content-Type: application/json' \
  -d '{"shareId":"<space-id>","relativePath":"photos/raw/big.cr3"}' \
  "http://127.0.0.1:3000/api/shareRestorePath"
```

`fetchedFromNetwork` odpowiada `false`, gdy treść pochodzi z twojego własnego magazynu. `GET
/api/shares/<space-id>/freed` listuje każdą zwolnioną ścieżkę z jej hashem i rewizją, więc ścieżka
zwolniona pozostaje rozróżnialna od tej, której selekcja nigdy nie obejmowała.

### Reguła nazwy zastrzeżonej

Wyłącznie `.kinhive-select` w **katalogu głównym** folderu Space jest traktowany jako lokalna
polityka selekcji:

- Nigdy nie jest wybierany do pobrania od peera, więc zdalny Space nie może nadpisać Twojego
  lokalnego `.kinhive-select`.
- Jest pomijany przy wykrywaniu plików lokalnych (`LocalExtra`), więc trzymanie `.kinhive-select` w
  `./sync/from-owner` nigdy nie wywołuje konfliktu.
- Jest zastrzeżony również w Space z prawem zapisu, więc nigdy nie jest publikowany do innych
  peerów.
- Plik o tej samej nazwie w podkatalogu (np. `sub/.kinhive-select`) jest zwykłym plikiem i
  synchronizuje się normalnie.

## Weryfikacja synchronizacji

Dwie niezależne kontrole. Zrób obie — pierwsza może przejść, gdy druga zawiedzie, a to druga
dowodzi, że zawartość dotarła.

**1. Własny postęp węzła.** Obserwuj, jak faza przechodzi przez swoje wartości:

```bash
curl -s -H "Authorization: Bearer $(cat ./admin.token)" \
  "http://127.0.0.1:3000/api/shareSyncProgress?shareId=<space-id>"
```

`phase` przebiega `queued` → `discovering-local-state` → `fetching-manifest` → `applying-plan` →
`completed` albo kończy się na `error` z `isError: true` i `message`. `processedItems` i
`totalItems` liczą pliki. `404` oznacza, że dla tego id nie ma postępu — albo id jest błędne,
albo Space został dołączony bez ścieżki docelowej i nigdy nie zaczął się synchronizować.

Identyfikator Space to `id` w odpowiedzi dołączenia; widać go też w szczegółach folderu w UI.
`GET /api/sharesList` wypisuje każdy Space znany temu węzłowi wraz z `id` i `rootPath`.

**2. Plik na dysku, po sumie kontrolnej.** To jest kontrola, która ma znaczenie. Porównaj plik w
Space właściciela z tą samą ścieżką względną pod Twoim celem:

```bash
sha256sum ./sync/from-owner/<file>          # macOS: shasum -a 256 ./sync/from-owner/<file>
```

Obie sumy muszą się zgadzać. Faza `completed` z `processedItems: 0` nie dowodzi niczego — to jest
to, co raportuje Space, w którym nie ma nic nowego do pobrania.

**Do tej kontroli użyj pliku o rozmiarze co najmniej kilku megabajtów.** Iroh inline'uje małe
bloby: plik kilkubajtowy jest trzymany wewnątrz bazy blobów, a nie jako osobny plik bloba, więc
może pojawić się w celu bez żadnego transferu w sieci. Plik 26-bajtowy dowodzi ścieżki metadanych,
nie ścieżki treści. Jeśli chcesz potwierdzić, że realny transfer się odbył, sprawdź też, że store
blobów węzła urósł mniej więcej o rozmiar pliku:

```bash
du -sh ./data/blobs
```

Store blobów trzyma własną kopię tego, co pobrał, więc rośnie mniej więcej o rozmiar
zsynchronizowanej zawartości — stąd bierze się szacunek „dwie kopie” miejsca na dysku.

## Pomiar synchronizacji

Zanim zmierzysz przepustowość, sprawdź, **która ścieżka** niesie ruch. API peerów to raportuje:

```bash
curl -s -H "Authorization: Bearer $(cat ./admin.token)" \
  "http://127.0.0.1:3000/api/sharePeers?shareId=<space-id>"
```

Każdy wpis niesie `connectionPath` (`direct`, `relay` albo `unknown`), `syncState`,
`transferDirection` i `capability`. UI pokazuje te same wartości na liście peerów folderu.

**Ścieżka `relay` mierzy przekaźnik, nie produkt.** Kiedy dwa peery nie potrafią sięgnąć się
bezpośrednio, ruch spada do współdzielonego serwera przekaźnikowego, a publiczny przekaźnik
ogranicza duże transfery — duży plik przez przekaźnik może się zatrzymać albo zawieść tam, gdzie
ten sam plik po ścieżce bezpośredniej przechodzi. To warunek sieciowy, nie defekt do zgłoszenia:
naprawą jest osiągalny albo przekierowany port UDP po stronie **udostępniającego**, żeby peery
mogły ustanowić ścieżkę bezpośrednią.

Więc: najpierw sprawdź `connectionPath` i zapisz go razem z liczbą. Liczba przepustowości bez
ścieżki obok niej nie jest pomiarem.

Aby zmierzyć, zanotuj czas zegarowy od realizacji zaproszenia do fazy `completed` oraz bajty,
które się przemieściły:

- **Bajty** — rozmiar zsynchronizowanej zawartości (`du -sb ./sync/<cel>`; macOS: `du -sk`
  podaje bloki 1 KiB, pomnóż przez 1024), albo przyrost
  `./data/blobs`. Napisz, którego użyłeś; to nie są te same liczby, bo store blobów trzyma własną
  kopię.
- **Czas zegarowy** — od żądania dołączenia do `phase: completed`. Powiedz, czy zegar startował od
  kliknięcia, czy od pierwszego odpytania w `applying-plan`, i czy odpytywałeś ręcznie.
- **Ścieżka** — `connectionPath` w momencie transferu, z endpointu powyżej.
- **Kształt** — ile plików, ich łączny rozmiar i największy pojedynczy plik. Jeden plik 60 MB i
  sześćset małych plików to różne obciążenia i nie należy ich porównywać.

Zgrubna liczba wystarczy. Chodzi o liczbę, którą ktoś potrafi odtworzyć, nie o benchmark.

## Raport

Użyteczny raport odpowiada na te pytania, w tej kolejności:

1. Co uruchomiłeś: oba tagi obrazów, system hosta i czy stos wstał za pierwszym razem.
2. Do czego dołączyłeś: rozmiar i liczba plików Space oraz kształt ścieżki docelowej (nie sama
   ścieżka).
3. Co zmierzyłeś: bajty, czas zegarowy i `connectionPath`.
4. Co poszło nie tak, według numeru kroku w tym dokumencie, z dokładnym komunikatem, który
   zobaczyłeś.

**Nigdy nie umieszczaj w raporcie danych infrastruktury.** Żadnych nazw hostów, adresów IP,
numerów portów, URL-i, ścieżek plików, stringów zaproszeń, identyfikatorów węzłów ani zawartości
plików — w zgłoszeniu na GitHubie, wiadomości na czacie ani na zrzucie ekranu. Wszystkie one
identyfikują węzeł albo przyznają do niego dostęp. Opisz kształt: „laptop w sieci domowej”,
„ścieżka przez przekaźnik”, „plik 60 MB”. Jeśli opiekun potrzebuje konkretnej wartości, żeby coś
odtworzyć, poprosi o nią prywatnym kanałem.

Zredaguj, zanim wkleisz: zrzut ekranu UI może nieść identyfikator węzła i ścieżki folderów, a
zrzut terminala może nieść string zaproszenia.

## Rozwiązywanie problemów

**Pobranie jest odrzucane jako denied albo unauthorized.** Brakuje logowania do rejestru albo
Twoje konto nie ma przyznanego dostępu do odczytu pakietów. Patrz
[Pobranie obrazów](#pobranie-obrazów). Publiczne repozytorium nie czyni pakietów publicznymi.

**Token jest odrzucany.** Wklejasz token niewłaściwego węzła. Ten, którego chce ten węzeł, to
`admin.token` w jego własnym katalogu `./data` — skopiuj go tak, jak pokazano w
[Pierwsze uruchomienie i token administratora](#pierwsze-uruchomienie-i-token-administratora).
Jeśli ustawiłeś `BACKEND_ADMIN_TOKEN`, ta wartość wygrywa z plikiem.

**`cat ./data/admin.token` mówi permission denied.** Plik ma `0600` i należy do uid wewnątrz
kontenera — 65532, o ile nie ustawiłeś `KINHIVE_BACKEND_UID`. Odczytaj go przez `sudo` albo
skopiuj jako swój użytkownik przez
`docker compose cp backend:/data/iroh/admin.token ./admin.token`.

**Dołączenie jest odrzucane jako read-only.** Ścieżka docelowa leży na mountcie, który kontener
widzi jako tylko do odczytu. Wybierz ścieżkę pod `./sync`, który plik compose montuje zapisywalnie.

**Dołączenie się udaje, ale nic się nie pobiera.** Nie podano ścieżki docelowej. Usuń Space i
dołącz ponownie ze ścieżką pod `/sync`.

**`phase: error` z komunikatem o providerach.** Przeczytaj komunikat — nazywa klasę błędu i
providerów, których próbowano. Jeśli `connectionPath` to `relay`, zobacz najpierw
[Pomiar synchronizacji](#pomiar-synchronizacji): para wyłącznie przez przekaźnik ogranicza duże
pliki.

**UI jest nieosiągalny z innej maszyny.** Port jest domyślnie publikowany na `127.0.0.1`. Patrz
[Dostęp do UI z innej maszyny](#dostęp-do-ui-z-innej-maszyny) i przedkładaj tunel SSH nad
publikowanie portu.

**Nic nie przetrwa restartu.** Stan żyje w `./data`. Jeśli ten katalog nie jest tym, który
kontener montuje pod `/data/iroh`, odtworzony kontener startuje ze świeżą tożsamością i nowym
tokenem. Sprawdź blok `volumes`, zanim uznasz, że węzeł stracił dane.
