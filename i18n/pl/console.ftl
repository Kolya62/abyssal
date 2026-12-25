# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (pl): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

# review
console-no-tokens = W „{ $line }” nie ma nic do wykonania.
# review
console-unknown-command = Nieznane polecenie „{ $name }”. Wpisz help, aby zobaczyć listę.
# review
console-help-unknown = Nie ma polecenia „{ $name }”.
# review
console-cheat-required = „{ $command }” to polecenie kodów. Najpierw włącz kody poleceniem enablecheats.
# review
console-cheat-achievements = Włączenie kodów wyłącza osiągnięcia do ponownego uruchomienia gry.
# review
console-cheats-enabled = Polecenia kodów są włączone.
# review
console-achievements-off = Osiągnięcia są wyłączone do końca tej sesji.
# review
console-not-permitted = Nie masz uprawnień do „{ $name }”.
# review
console-sent-to-server = Wysłano do serwera: { $line }
# review
console-warning = Ostrzeżenie: { $text }
# review
console-inner-exception = Przyczyna: { $text }
# review
console-no-matching-character = Żadna postać nie pasuje.
# review
console-several-characters = Pasuje kilka postaci. Dodaj indeks od 0 do { $max }, aby wybrać.
# review
console-character-index-range = Indeks poza zakresem. Użyj od 0 do { $max }.
# review
console-character-you = { $name } (ty)
# review
console-no-controlled-character = Nie sterujesz żadną postacią.
# review
console-give-no-item = Podaj przedmiot.
# review
console-item-not-found = Nie ma przedmiotu „{ $item }”.
# review
console-item-did-you-mean = Może „{ $name }”?
# review
console-item-quote-hint = Nazwy ze spacjami ujmij w cudzysłów: spawnitem "{ $name }"
# review
console-item-spawn-failed = Nie udało się utworzyć przedmiotu (argumenty: { $args }).
# review
console-spawn-bad-team = „{ $value }” nie jest drużyną.
# review
console-spawn-bad-crew-flag = Nie można odczytać „{ $value }” jako „dodaj do załogi”; używam { $default }.
# review
console-teleport-not-in-round = Teleportacja działa tylko podczas rundy.
# review
console-teleport-unknown-location = Nieznane miejsce teleportacji „{ $location }”.
# review
console-teleport-no-character = Nie ma kogo teleportować; sprawdź argumenty.
# review
console-godmode-on = Tryb boga włączony dla { $name }
# review
console-godmode-off = Tryb boga wyłączony dla { $name }
# review
console-affliction-no-strength = Podaj siłę dolegliwości.
# review
console-affliction-unknown = Nieznana dolegliwość „{ $name }”.
# review
console-affliction-bad-strength = „{ $value }” nie jest prawidłową siłą.
# review
console-healed = { $name }: usunięto obrażenia i zwykłe dolegliwości
# review
console-healed-all = { $name }: usunięto wszystkie dolegliwości
# review
console-killed = { $name }: zabity
# review
console-freecam-on = Wolna kamera włączona
# review
console-freecam-off = Wolna kamera wyłączona
# review
console-freecam-lost-character = Nie można wrócić do poprzedniej postaci: nie żyje lub zniknęła.
# review
console-pause-state = { $paused ->
    [true] Gra wstrzymana
   *[false] Gra wznowiona
}
# review
console-pause-multiplayer = W grze wieloosobowej nie można wstrzymać gry.
# review
console-toggle = { $feature }: { $on ->
    [true] wł.
   *[false] wył.
}
# review
console-bind-missing = Podaj klawisz i polecenie.
# review
console-bind-bad-key = „{ $key }” nie jest klawiszem ani przyciskiem myszy.
# review
console-bind-done = { $key } wykonuje teraz „{ $command }”.
# review
console-bind-duplicate = { $key } już wykonuje „{ $existing }”; po naciśnięciu wykonają się oba.
# review
console-unbind-missing = Podaj klawisz do zwolnienia.
# review
console-unbind-done = Usunięto przypisanie klawisza.
# review
console-savebinds-question = Zapisane przypisania mogą utrudnić sterowanie grą. Zapisać przypisania ({ $count })? Y/N
# review
console-savebinds-aborted = Nie zapisano przypisań klawiszy.
# review
console-prefab-entry = - { $name } ({ $tags }), powiązania: { $links }
# review
console-savebinds-done = Zapisano przypisania klawiszy.
# review
console-savebinds-failed = Nie udało się zapisać przypisań klawiszy: { $error }
# review
console-dump-failed = Nie udało się zapisać { $path }: { $error }
# review
console-log-folder-failed = Nie udało się utworzyć folderu dziennika konsoli { $path }: { $error }
# review
console-log-write-failed = Nie udało się zapisać dziennika konsoli { $path }: { $error }
# review
console-not-available = „{ $command }” nie jest jeszcze dostępne w Abyssal.
# review
console-needs-round = „{ $command }” działa tylko podczas rundy.
# review
console-no-tasks = Brak zadań w tle.
# review
console-no-debug-overlay = Abyssal jeszcze nie rysuje tego widoku debugowania.
# review
console-objective-usage = Użycie: objective add|complete|fail|remove <id> [id rodzica]
# review
console-no-main-menu = Widok okrętu nie ma menu głównego, do którego można wrócić.
# review
console-kit-missing = Podaj zestaw: k, m, y, u, f9, f10 lub f11.
# review
console-spawn-failed = Nie udało się utworzyć „{ $name }”: { $error }
# review
console-spawn-at-cursor = Brak jeszcze punktów odrodzenia: utworzono przy kursorze.
# review
console-clipboard-failed = Schowek niedostępny: { $error }
# review
console-overlay-fps = FPS: { $fps }
# review
console-overlay-physics = Fizyka: { $rate }
# review
console-debug-wall-damage = Uszkodzenie: { $percent }%
# review
console-overlay-frame = Klatka: { $avg } ms (maks. { $max } ms)
# review
console-feature-los = Linia wzroku
# review
console-feature-lighting = Oświetlenie
# review
console-feature-debugdraw = Rysowanie debugowania
# review
console-feature-debugdrawlos = Debugowanie linii wzroku
# review
console-feature-debugwiring = Debugowanie okablowania
# review
console-feature-devmode = Tryb dewelopera
# review
console-feature-debugdrawlocalization = Debugowanie kluczy tekstowych
# review
console-feature-fpscounter = Licznik FPS
# review
console-feature-showperf = Statystyki wydajności
# review
console-feature-hudlayoutdebugdraw = Debugowanie układu HUD
# review
console-feature-interactdebugdraw = Debugowanie interakcji
# review
console-feature-hud = HUD
# review
console-feature-editwater = Edycja wody
# review
console-feature-editfire = Wstawianie ognia
# review
console-feature-verboselogging = Szczegółowy dziennik
# review
console-feature-godmode-mainsub = Tryb boga głównego okrętu
# review
console-crewai-enabled = SI załogi włączona
# review
console-crewai-disabled = SI załogi wyłączona
# review
console-enemyai-enabled = SI potworów włączona
# review
console-enemyai-disabled = SI potworów wyłączona
# review
console-monster-restrictions = Ograniczenia celów potworów: { $set }
# review
console-monster-restrictions-bad = „{ $value }” nie jest ograniczeniem celów (użyj None, PlayerCharacters, PlayerSubmarines rozdzielonych przecinkami).

# Video playback (docs/specs/video-playback.md §11.2).
video-open-failed = Nie udało się odtworzyć filmu { $path }: { $reason }
video-intro-failed = Nie udało się odtworzyć filmu wprowadzającego { $path }; filmy wprowadzające są wyłączone do końca tej sesji.
video-dlc-ending-failed = Nie udało się wczytać filmu końcowego Home & Harbor { $path }.
video-not-found = Nie znaleziono filmu: { $path }
video-decode-error = Film { $path }: nie udało się zdekodować klatki { $frame }; oczekiwanie na następną klatkę kluczową.
video-reason-not-found = nie znaleziono pliku
video-reason-container = to nie jest plik WebM/Matroska
video-reason-no-video = brak ścieżki wideo
video-reason-codec = nieobsługiwany kodek wideo { $codec }
video-reason-file-too-large = plik jest za duży
video-reason-picture-too-large = obraz jest za duży

# Ballast flora (docs/specs/ballast-flora.md §3.4).
# review
console-ballastflora-infected = Pompa { $pump } zainfekowana przez { $prefab } w pomieszczeniu { $hull }.
# review
console-ballastflora-no-pump = Brak pompy balastowej bez flory balastowej do zainfekowania.
# review
console-ballastflora-unknown = Nie ma flory balastowej „{ $name }”.
# review
console-ballastflora-growthwarp = Przyspieszony wzrost flory balastowej: następne { $amount } gałęzi wyrośnie w kolejnych tikach.
# review
console-ballastflora-usage = Użycie: ballastflora infect [identyfikator] | ballastflora growthwarp [liczba]

# Talents and experience (docs/specs/talents/06-ui.md §7).
# review
console-talent-unknown = Nie znaleziono talentu „{ $name }”.
# review
console-talent-given = { $name } ma teraz talent „{ $talent }”.
# review
console-talent-job-unknown = Nie znaleziono zawodu „{ $name }”.
# review
console-talent-no-tree = Zawód „{ $name }” nie ma talentów.
# review
console-experience-missing = Podaj ilość doświadczenia.
# review
console-experience-no-info = Ta postać nie może zdobywać doświadczenia.
# review
console-experience-bad = „{ $value }” nie jest liczbą całkowitą.
# review
console-experience-given = { $name }: dodano { $amount } doświadczenia
# review
console-garden-number = Podaj liczbę.
# review
console-garden-delay = Rośliny próbują rosnąć co { $value } s.
# review
console-garden-speed = Rośliny rosną { $value } razy szybciej.
# review
console-garden-health = Zdrowie ustawione na { $value } %, liczba roślin: { $count }.
# review
console-tainted-no-gene = Pod kursorem nie ma materiału genetycznego.
# review
console-tainted-on = Materiał genetyczny jest teraz skażony.
# review
console-tainted-off = Materiał genetyczny jest teraz czysty.
# review
console-campaign-teleport-on = Teleportacja na mapie kampanii jest włączona. Kliknij dwukrotnie miejsce, aby się tam przenieść; z klawiszem Alt zostanie od razu wczytane.
# review
console-campaign-teleport-off = Teleportacja na mapie kampanii jest wyłączona.
# review
console-no-campaign = Nie ma kampanii.
# review
console-server-command = Polecenie dla serwera: { $line }
