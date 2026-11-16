// User-facing labels shipped by the product (Polish). Every key carries its
// Polish wording; en.mts stays the English code/fallback dictionary.
import type { Dictionary } from "./en.mts";

export const pl: Dictionary = {
	"app.title": "Kinhive",
	"app.loading": "Ładowanie…",
	"app.menu": "Menu",

	// Accessible names for icon-only controls.
	"a11y.close": "Zamknij",

	"nav.overview": "Przegląd",
	"nav.folders": "Moje foldery",
	"nav.shared": "Udostępnione mi",
	"nav.links": "Zaproszenia",
	"nav.people": "Osoby z dostępem",
	"nav.network": "Sieć",
	"nav.settings": "Lokalizacje",
	"nav.group.folders": "Foldery",
	"nav.group.access": "Dostęp",
	"nav.group.settings": "Ustawienia",

	"action.shareFolder": "Udostępnij folder",
	"action.addFromLink": "Dodaj z linku",
	"action.add": "Dodaj",
	"action.choose": "Wybierz…",
	"action.cancel": "Anuluj",

	"share.title": "Udostępnij folder",
	"share.submit": "Udostępnij",
	"share.creating": "Tworzenie…",
	"share.namePlaceholder": "Dokumentacja projektu",
	"share.pathPlaceholder": "/data/shared/docs",
	"share.pathRequired": "Wymagany jest folder lokalny.",
	"share.autoGrantTo": "Te urządzenia dostaną dostęp automatycznie:",

	"join.title": "Dodaj folder z linku",
	"join.submit": "Dodaj",
	"join.adding": "Dodawanie…",
	"join.invitePlaceholder": "Wklej link zaproszenia",
	"join.pathPlaceholder": "/data/sync/incoming",
	"join.linkValidUntil": "Link ważny do {date}",
	"join.linkExpired": "Ten link wygasł {date}",

	"field.name": "Nazwa",
	"field.localPath": "Folder na tym urządzeniu",
	"field.inviteLink": "Link zaproszenia",
	"field.suggested": "Sugerowane lokalizacje",

	"folder.invite": "Zaproś",
	"folder.details": "Szczegóły",

	"access.edit": "Może edytować",
	"access.view": "Tylko podgląd",

	"reuse.single": "Jednorazowy",
	"reuse.reusable": "Wielokrotny",
	"reuse.reusableUnlimited": "Wielokrotny (bez limitu)",
	"reuse.limited": "Z limitem użyć",

	"links.title": "Aktywne zaproszenia",
	"links.disable": "Wyłącz link",
	"links.status.active": "Aktywny",
	"links.status.used": "Wykorzystany",
	"links.status.off": "Wyłączony",
	"links.emptyTitle": "Brak aktywnych linków wychodzących",
	"links.emptyBody":
		"Otwórz folder i wybierz {invite}, aby utworzyć link z podglądem lub edycją. Utworzone linki będą widoczne tutaj do czasu ich wyłączenia lub wygaśnięcia.",
	"links.viewOnlyLink": "Link tylko do podglądu",
	"links.editLink": "Link z możliwością edycji",
	"links.folder": "Folder:",
	"links.policy.maxUses": "maks. {max} użyć",
	"links.policy.reusable": "wielokrotny",
	"links.uses": "Użycia:",
	"links.expires": "Wygasa:",

	"people.revoke": "Odbierz dostęp",
	"people.revokeScope":
		"Drugie urządzenie nie zostanie powiadomione i zachowa pliki, które już zsynchronizowało.",

	"device.this": "To urządzenie",
	"device.id": "ID urządzenia",
	"device.tech": "Szczegóły techniczne",

	"activity.title": "Aktywność",
	"activity.empty": "Nic się jeszcze nie wydarzyło.",

	"theme.toDark": "Przełącz na tryb ciemny",
	"theme.toLight": "Przełącz na tryb jasny",

	"admin.title": "Wymagany token administratora",
	"admin.body":
		"Aplikacja jest zablokowana. Wklej token administratora tego urządzenia (admin.token w katalogu danych), aby kontynuować.",
	"admin.fieldLabel": "Token administratora",
	"admin.placeholder": "token administratora",
	"admin.unlock": "Odblokuj",
	"admin.rejected":
		"Ten token został odrzucony — sprawdź admin.token w katalogu danych i spróbuj ponownie.",

	"command.title": "Paleta poleceń",
	"command.placeholder": "Wpisz polecenie…",
	"command.goTo": "Przejdź do",

	"issue.title": "Utwórz link",
	"issue.folder": "Folder",
	"issue.selectFolder": "Wybierz folder",
	"issue.accessLevel": "Poziom dostępu",
	"issue.reusePolicy": "Sposób użycia",
	"issue.maxUses": "Maksymalna liczba użyć",
	"issue.expiresAt": "Wygasa",
	"issue.creating": "Tworzenie…",
	"issue.readOnlyEditError":
		"Nie można utworzyć linku z edycją: {path} znajduje się w lokalizacji tylko do odczytu {target}.",

	"details.title": "Szczegóły folderu",
	"details.intro":
		"Zaproś osoby, dopasuj dostęp do linków i śledź synchronizację w jednym miejscu.",
	"details.loading": "Ładowanie szczegółów udostępniania folderu…",
	"details.folderId": "ID folderu",
	"details.yourAccess": "Twój dostęp",
	"details.localDir": "Folder lokalny",
	"details.noLocalDir": "Brak zapisanego folderu lokalnego",
	"details.conflictsIntro":
		"Pliki, których nie udało się zsynchronizować automatycznie.",
	"details.conflictTimes": "Zapisano {created} · Zaktualizowano {updated}",
	"details.resolveAllLocal": "Rozwiąż wszystkie — zachowaj lokalne",
	"details.resolveAllRemote": "Rozwiąż wszystkie — zachowaj zdalne",
	"details.keepLocal": "Zachowaj lokalne",
	"details.keepRemote": "Zachowaj zdalne",
	"details.keepBoth": "Zachowaj oba",
	"details.createLink": "Utwórz link zaproszenia",
	"details.createLinkIntro":
		"Wybierz, co ma pozwalać link do tego folderu, zanim go udostępnisz.",
	"details.reuse": "Sposób użycia",
	"details.badgeUsesMax": "maks. {count} użyć",
	"details.badgeLinkExpires": "Link do {date}",
	"details.badgeAccessExpires": "Dostęp do {date}",
	"details.badgeNoAccessTerm": "Dostęp bez terminu",
	"details.useLimit": "Limit użyć",
	"details.linkLifetime": "Link ważny przez",
	"details.linkTtlHours": "{count} godz.",
	"details.accessLifetime": "Dostęp ważny przez",
	"details.noAccessTerm": "Bez terminu",
	"details.linkOutlivesAccess": "Link nie może być ważny dłużej niż dostęp",
	"details.invites": "Zaproszenia",
	"details.noInvites": "Brak zaproszeń.",
	"details.inviteCreated": "Utworzono {date}",
	"details.inviteLinkExpires": "Link do {date}",
	"details.inviteAccessExpires": "Dostęp do {date}",
	"details.revokeInvite": "Odwołaj zaproszenie",
	"details.revokeAccess": "Odbierz dostęp",
	"details.creatingLink": "Tworzenie linku…",
	"details.createLinkButton": "Utwórz link",
	"details.linkPlaceholder": "Utworzony link pojawi się tutaj.",
	"details.copyLink": "Kopiuj link",
	"details.copyId": "Kopiuj ID",
	"details.copied": "Skopiowano",
	"details.removeFolder": "Usuń folder",
	"details.removeConfirmTitle": "Usunąć folder?",
	"details.removeConfirmBody":
		"Spowoduje to wyłączenie wszystkich aktywnych linków do tego folderu i usunięcie kopii jego danych z tego urządzenia. Pliki na dysku nie zostaną usunięte.",
	"details.removeConfirmWarn": "Tej operacji nie można cofnąć.",
	"details.removing": "Usuwanie…",
	"details.remove": "Usuń",
	"details.purgeFolder": "Usuń dane folderu",
	"details.purgeConfirmTitle": "Usunąć dane folderu?",
	"details.purgeConfirmBody":
		"Spowoduje to usunięcie folderu z tego urządzenia, skasowanie jego zsynchronizowanych plików i lokalnych danych. Nie wpływa to na właściciela ani inne urządzenia.",
	"details.purgeConfirmWarn":
		"Zsynchronizowane pliki zostaną usunięte z tego urządzenia. Tej operacji nie można cofnąć.",
	"details.purging": "Usuwanie…",
	"details.purge": "Usuń dane",

	"selection.title": "Wybór do pobrania",
	"selection.counts": "{selected} na dysku · {excluded} pominięte",
	"selection.empty": "Ten folder nie ma jeszcze zawartości.",
	"selection.fileLabel": "Plik wyboru",
	"selection.fileHint":
		"Jedna reguła w linii. Zaznaczenie zapisuje regułę za Ciebie; ręczna zmiana robi to samo.",
	"selection.save": "Zapisz wybór",
	"selection.saving": "Zapisywanie…",
	"selection.parseError": "Ten plik się nie parsuje, więc nic się nie pobiera",
	"selection.parseErrorHint":
		"Popraw linię poniżej albo zapisz poprawny plik. Do tego czasu zapisany plik zostaje bez zmian.",
	"selection.inherited": "przez {rule}",
	"selection.toggleFolder": "Przełącz {name}",
	"selection.toggleFile": "Przełącz {name}",
	"selection.folder.whole": "Cały folder",
	"selection.folder.wholeHint":
		"Pliki dodane tu później trafią na dysk bez żadnej akcji.",
	"selection.folder.files": "Tylko {count} plików",
	"selection.folder.filesHint":
		"Dokładnie te pliki. Plik opublikowany obok nich zostaje poza dyskiem.",
	"selection.folder.exception": "{count} pominięte",
	"selection.folder.exceptionHint": "{size} zostaje poza dyskiem",
	"selection.folder.none": "Nie jest kopiowany",
	"selection.folder.noneHint": "Nic z tego folderu się nie pobiera.",
	"selection.kind.mirrored": "Na dysku",
	"selection.kind.available": "Dostępny",
	"selection.kind.freed": "Zwolniony",
	"selection.saved":
		"Zapisano. {selected} ścieżek zacznie się pobierać, {deselected} przestanie.",
	"selection.savedPaths": "Pierwsze ścieżki: {paths}",
	"selection.publish.title": "Wybór do publikacji",
	"selection.publish.disabled":
		"Jeszcze niedostępne dla tego folderu: reguły publikacji nie mają API.",
	"selection.download.disabled":
		"Ten folder nie jest tu kopiowany, więc nie ma wyboru do pobrania.",

	"conflict.one": "konflikt synchronizacji",
	"conflict.many": "konflikty synchronizacji",

	"overview.online": "Online",
	"overview.offline": "Brak połączenia",
	"overview.checking": "Sprawdzanie…",
	"overview.folders": "Foldery",
	"overview.pending": "Oczekujące",
	"overview.allFolders": "Wszystkie foldery",
	"overview.relay": "Przekaźnik",
	"overview.directOnly": "Tylko bezpośrednio",
	"overview.addresses": "Znane adresy",
	"overview.watchers": "Aktywni obserwujący",
	"overview.fetching": "Pobieranie stanu urządzenia…",
	"overview.network": "Pokaż sieć",
	"overview.freshTitle": "Zacznij tutaj",
	"overview.freshBody":
		"Udostępnij folder z tego urządzenia albo dodaj folder z cudzego linku zaproszenia.",
	"overview.noDevices":
		"Żadne inne urządzenie nie jest jeszcze połączone. Udostępnione foldery zostają na tym urządzeniu, dopóki ktoś nie dołączy.",

	"attention.title": "Wymaga uwagi",
	"attention.syncError": "Synchronizacja nie powiodła się",
	"attention.stalled": "Synchronizacja stanęła",
	"attention.invite": "Zaproszenie wygasa {date}",
	"attention.resolve": "Rozwiąż",
	"attention.inspect": "Sprawdź",
	"attention.show": "Pokaż",
	"attention.more": "Jeszcze {count}",
	"attention.summary": "Wymaga uwagi: {count}",
	"attention.folder": "Folder: {name}",

	"swarm.none": "Brak urządzeń",
	"swarm.label":
		"{folder}: urządzenia {devices}, połączone {connected}, {direction}, {path}",
	"swarm.devices": "Urządzenia: {count}",
	"swarm.connected": "Połączone: {count}",

	"network.title": "Sieć",
	"network.intro":
		"Każdy folder z informacją, z kim jest udostępniony, w którą stronę płyną zmiany i kiedy ostatnio coś się zmieniło.",
	"network.folder": "Folder",
	"network.role": "Rola",
	"network.role.owner": "Udostępniony przeze mnie",
	"network.role.joined": "Dołączony",
	"network.devices": "Urządzenia",
	"network.direction": "Kierunek",
	"network.sync": "Synchronizacja",
	"network.lastActivity": "Ostatnia aktywność",
	"network.empty": "Brak folderów do pokazania.",
	"network.expand": "Pokaż szczegóły",
	"network.collapse": "Ukryj szczegóły",
	"network.noActivity": "Brak aktywności",
	"network.noDevices": "Brak urządzeń",

	"degraded.banner":
		"Brak połączenia z tym urządzeniem. Pokazujemy ostatni znany stan z {time}.",
	"degraded.stale": "stan z {time}",

	"peers.empty": "Nikt jeszcze nie jest połączony.",
	"peers.path": "Ścieżka:",
	"peers.direction": "Kierunek:",
	"peers.syncLabel": "Synchronizacja:",
	"peers.shareCount": "udostępnienia",
	"peers.manage":
		"Zarządzaj urządzeniami i osobami, które mogą otworzyć ten folder.",
	"peers.emptyTitle": "Tylko Ty masz dostęp",
	"peers.emptyBody":
		"Utwórz link poniżej i udostępnij go osobie, której ufasz. Osoby, które dołączą, pojawią się tutaj ze swoim poziomem dostępu.",
	"peers.person": "Urządzenie",
	"peers.nameLabel": "Nazwa urządzenia",
	"peers.nameEdit": "Zmień nazwę",
	"peers.nameSave": "Zapisz nazwę",
	"peers.nameRequired": "Podaj nazwę.",
	"peers.nameTooLong": "Nazwa może mieć najwyżej 64 znaki.",
	"peers.trustSpaces": "Foldery z dostępem:",
	"peers.includeInNewSpaces": "Dodawaj do nowych folderów",
	"peers.bundle": "Pakiet",
	"peers.creationDefault": "Domyślne przy tworzeniu",
	"peers.revokeBundle": "Odwołaj pakiet",
	"peers.singleGrant": "Pojedyncze nadanie",
	"peers.trustBusy": "Zapisywanie…",

	"sync.syncing": "Synchronizowanie",
	"sync.upToDate": "Aktualne",
	"sync.needsAttention": "Wymaga uwagi",
	"sync.ready": "Gotowe",
	"sync.complete": "Synchronizacja zakończona",
	"sync.error": "Błąd synchronizacji",
	"sync.phase.discovering": "Skanowanie plików lokalnych…",
	"sync.phase.fetching": "Pobieranie listy plików z drugiego urządzenia…",
	"sync.phase.applying": "Wprowadzanie zmian…",
	"sync.items": "elementów",
	"sync.waiting": "Oczekiwanie na synchronizację",
	"sync.waitingBody":
		"Stan synchronizacji pojawi się tutaj, gdy ten folder zacznie wymieniać zmiany.",

	"conn.direct": "Połączenie bezpośrednie",
	"conn.relay": "Połączenie przez przekaźnik",
	"conn.pending": "Łączenie…",

	"dir.upload": "Wysyłanie zmian",
	"dir.download": "Odbieranie zmian",
	"dir.bidirectional": "Synchronizacja dwukierunkowa",
	"dir.idle": "Bezczynne",

	"storage.inspecting": "Sprawdzanie pamięci…",
	"storage.empty": "Nie wykryto pamięci.",
	"storage.readOnly": "RO",
	"storage.readWrite": "RW",

	"settings.locations": "Lokalizacje",

	"settings.diagnostics": "Diagnostyka",
	"settings.diagnosticsBody":
		"Zapisz jeden plik ze stanem tego urządzenia i zapisanymi błędami, żeby problem dało się obejrzeć bez rozmowy.",
	"settings.exportDiagnostics": "Eksportuj diagnostykę",
	"settings.exportSaved": "Zapisano. Dołącz plik do zgłoszenia.",
	"settings.exportFailed": "Nie udało się zapisać pliku. Spróbuj ponownie.",

	"shared.desc":
		"Foldery, do których dołączyłeś przez cudzy link zaproszenia, pojawiają się tutaj.",
	"shared.emptyTitle": "Brak folderów przychodzących",
	"shared.emptyBody":
		"Użyj {action}, gdy ktoś wyśle Ci link zaproszenia. Dołączone foldery pokażą tutaj swoją lokalizację docelową.",
	"shared.folder": "Folder udostępniony",
	"shared.localDest": "Lokalizacja docelowa:",
	"shared.noDest": "wybierz lokalizację przy dołączaniu",
	"shared.linkToken": "Token linku",

	"list.emptyTitle": "Brak udostępnionych folderów",
	"list.emptyBody":
		"Zacznij od udostępnienia folderu lokalnego z górnego paska. Gdy folder pojawi się na liście, użyj jego przycisku {invite}, aby zaprosić osoby i zarządzać linkami.",

	"card.unnamed": "Folder bez nazwy",
	"card.desc":
		"Zarządzaj osobami, poziomem dostępu i linkami zaproszeń w tym folderze.",
	"card.root": "Ścieżka główna:",

	"quickSelect.select": "Wybierz",

	"error.readOnlySource":
		"Nie można udostępnić folderu z lokalizacji tylko do odczytu {target}. Wybierz zapisywalny folder źródłowy.",
	"error.readOnlyTarget":
		"Nie można synchronizować do lokalizacji tylko do odczytu {target}. Wybierz zapisywalną lokalizację docelową.",
};
