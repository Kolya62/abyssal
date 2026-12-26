# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (pl).

# review
menu-version = Abyssal { $version } (gra { $game })
# review
menu-disclaimer = Abyssal to nieoficjalna reimplementacja silnika gry. Wymaga Twojej kopii oryginalnej gry.
# review
menu-not-implemented = Jeszcze niezaimplementowane
# review
settings-remote-content = Wczytuj wiadomości ze strony gry
# review
settings-remote-content-tooltip = Pokazuje kolumnę wiadomości w menu głównym i używa listy serwerów spamu ze strony gry. Domyślnie wyłączone: Abyssal nie łączy się z serwerami bez Twojej zgody.
# review
settings-use-steam = Używaj Steam
# review
settings-use-steam-tooltip = Potrzebne do osiągnięć, serwerów publicznych, znajomych i serwerów innych graczy. Dopóki Steam działa, pokazuje, że grasz, i liczy czas. Po wyłączeniu Abyssal w ogóle nie wczytuje Steam, a do serwerów dołączasz przez adres.
# review
settings-achievements = Osiągnięcia Steam
# review
settings-achievements-tooltip = Abyssal przekazuje Steam twoje osiągnięcia i liczby, na przykład przebyte kilometry. W tym celu Steam uruchamia się razem z grą. Po wyłączeniu Steam nic o tym nie wie i uruchamia się dopiero, gdy otworzysz ekrany gry wieloosobowej. Po użyciu kodów nie ma osiągnięć aż do ponownego uruchomienia gry.
# review
steam-off-by-setting = Steam jest wyłączony w ustawieniach: brak serwerów publicznych i znajomych. Możesz dołączyć przez adres.
# review
steam-off-no-library = Ta kopia gry nie ma biblioteki Steam dla tego systemu: brak serwerów publicznych i znajomych. Możesz dołączyć przez adres.
# review
steam-off-failed = Nie udało się uruchomić Steam: brak serwerów publicznych i znajomych. Możesz dołączyć przez adres.
# review
steam-off-logged-off = Nie zalogowano do Steam: brak serwerów publicznych i znajomych. Możesz dołączyć przez adres.
# review
settings-recommended = { $name } (zalecane)
# review
settings-texture-compression-tooltip = Tekstury zajmują wtedy około jednej czwartej pamięci karty graficznej, a różnicy nie widać. Skompresowane kopie powstają w tle, więc oszczędność widać od następnego uruchomienia.

# review
support-title = Wesprzyj autora (USDT)
# review
support-copy = Kliknij, aby skopiować adres
# review
support-warning = Wysyłaj tylko USDT i tylko w sieci podanej obok adresu. Inne monety lub sieci zostaną utracone.

# review
mods-folder-readonly = Abyssal nie zmienia folderu gry. Zrób to w oryginalnej grze lub w menedżerze plików.
# review
mods-code-not-supported = Ten mod zawiera kod C#. Abyssal jeszcze go nie uruchamia: wczytywane są tylko jego pliki zawartości.
# review
mods-code-off = Ten mod zawiera skrypty Lua, które nie działają. Można je włączyć w launcherze, w sekcji Mody.
# review
mods-code-on = Skrypty Lua tego moda działają.

# review
view-biome-unknown = Nieznany biom „{ $biome }”. Prawidłowe identyfikatory generowania poziomu: { $valid }

# review
circuitbox-filter = Filtr

# review
pause-menu-quit-game = Wyjdź z gry
# review
pause-menu-quit-game-verification = Wyjść z gry? Niezapisany postęp zostanie utracony.
# review
round-start-failed =
    Nie udało się rozpocząć rundy:
    { $error }

    Twoje zapisy nie zostały zmienione.

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
# review
npc-service-map = Mapa kampanii nie jest jeszcze zaimplementowana w Abyssal.

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

# review
gfx-anti-aliasing = Wygładzanie krawędzi
# review
gfx-anti-aliasing-tooltip = Wygładza poszarpane krawędzie ścian, obróconych przedmiotów i cieni. Tekst i interfejs pozostają ostre. Nie ma tego w oryginalnej grze.
# review
gfx-anti-aliasing-off = Wył.
# review
gfx-anti-aliasing-fxaa = FXAA (szybkie)
# review
gfx-anti-aliasing-smaa = SMAA (lepsze)
# review
gfx-world-resolution = Rozdzielczość świata
# review
gfx-world-resolution-tooltip = Rysuje świat większy niż okno i zmniejsza go: najczystszy obraz, ale nawet cztery razy więcej pracy dla karty graficznej. Nie ma tego w oryginalnej grze.
# review
gfx-world-resolution-window = Jak okno
# review
gfx-mipmaps = Mipmapy
# review
gfx-mipmaps-tooltip = Uspokaja migotanie drobnych szczegółów przy oddalonej kamerze. Zajmuje o jedną trzecią więcej pamięci grafiki. Nie ma tego w oryginalnej grze.

# review
server-start-failed = Nie udało się uruchomić serwera: { $error }

# review
net-mods-code-note = Kod w modach (C#, Lua, WebAssembly) nie jest instalowany ani uruchamiany.
# review
net-mods-code-found = Te mody zawierają kod, który nie zostanie uruchomiony, więc twoja gra może różnić się od gry na serwerze: { $mods }
# review
net-mods-other-game = Pliki gry na serwerze różnią się od twoich. Potrzebna jest ta sama wersja gry.
# review
net-mods-failed = Nie udało się pobrać moda „{ $mod }”. { $reason }
# review
net-mods-error-disk = Nie udało się odczytać lub zapisać jego plików.
# review
net-mods-error-large = Jest za duży.
# review
net-mods-error-broken = To, co przysłał serwer, jest uszkodzone lub niedozwolone.
# review
net-mods-error-manifest = Nie można go wczytać.
# review
net-mods-error-plugin = Zawiera wtyczkę, której serwer nie może wysyłać.
# review
net-mods-error-hash = Serwer przysłał inny mod niż ten, którego używa.
# review
net-mods-content-failed = Nie udało się wczytać gry z modami serwera: { $reason }

# review
server-settings-without-effect = * Na serwerach Abyssal jeszcze nie działa.

# The Workshop in the Mods tab.
# review
workshop-needs-steam = Lista popularnych modów pochodzi ze Steam. Uruchom Steam i zaloguj się, aby ją zobaczyć.
# review
workshop-nothing-found = Żaden mod nie pasuje do tych słów.
