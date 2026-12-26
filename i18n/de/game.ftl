# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (de).

# review
menu-version = Abyssal { $version } (Spiel { $game })
# review
menu-disclaimer = Abyssal ist eine inoffizielle Neuimplementierung der Spiel-Engine. Es benötigt deine eigene Kopie des Originalspiels.
# review
menu-not-implemented = Noch nicht umgesetzt
# review
settings-remote-content = Neuigkeiten von der Spiel-Website laden
# review
settings-remote-content-tooltip = Zeigt die Neuigkeiten im Hauptmenü und nutzt die Spam-Serverliste der Spiel-Website. Standardmäßig aus: Abyssal kontaktiert ohne deine Erlaubnis keinen Server.
# review
settings-use-steam = Steam verwenden
# review
settings-use-steam-tooltip = Wird für Errungenschaften, für die öffentlichen Server, für Freunde und für Server anderer Spieler gebraucht. Solange Steam läuft, zeigt es an, dass du spielst, und zählt die Zeit. Ist dies aus, lädt Abyssal Steam gar nicht, und du trittst Servern über ihre Adresse bei.
# review
settings-achievements = Steam-Errungenschaften
# review
settings-achievements-tooltip = Abyssal meldet Steam deine Errungenschaften und Zahlen wie die zurückgelegten Kilometer. Dafür startet Steam zusammen mit dem Spiel. Ist dies aus, erfährt Steam nichts davon und startet erst, wenn du die Mehrspieler-Bildschirme öffnest. Nach Cheats gibt es keine Errungenschaften, bis du das Spiel neu startest.
# review
steam-off-by-setting = Steam ist in den Einstellungen ausgeschaltet: keine öffentlichen Server oder Freunde. Du kannst über eine Adresse beitreten.
# review
steam-off-no-library = Diese Kopie des Spiels hat keine Steam-Bibliothek für dieses System: keine öffentlichen Server oder Freunde. Du kannst über eine Adresse beitreten.
# review
steam-off-failed = Steam konnte nicht gestartet werden: keine öffentlichen Server oder Freunde. Du kannst über eine Adresse beitreten.
# review
steam-off-logged-off = Du bist nicht bei Steam angemeldet: keine öffentlichen Server oder Freunde. Du kannst über eine Adresse beitreten.
# review
settings-recommended = { $name } (empfohlen)
# review
settings-texture-compression-tooltip = Texturen belegen dann nur etwa ein Viertel des Grafikspeichers; ein Unterschied ist nicht zu sehen. Die komprimierten Kopien entstehen im Hintergrund, daher wirkt es ab dem nächsten Start.

# review
support-title = Den Autor unterstützen (USDT)
# review
support-copy = Klicken, um die Adresse zu kopieren
# review
support-warning = Sende nur USDT und nur über das neben der Adresse angegebene Netzwerk. Andere Coins oder Netzwerke gehen verloren.

# review
mods-folder-readonly = Abyssal verändert den Spielordner nicht. Mach das im Originalspiel oder in deinem Dateimanager.
# review
mods-code-not-supported = Diese Mod enthält C#-Code. Abyssal führt ihn noch nicht aus: Nur ihre Inhaltsdateien werden geladen.
# review
mods-code-off = Diese Mod enthält Lua-Skripte, die nicht laufen. Im Launcher lassen sie sich unter Mods einschalten.
# review
mods-code-on = Die Lua-Skripte dieser Mod laufen.

# review
view-biome-unknown = Unbekanntes Biom „{ $biome }“. Gültige Bezeichner der Levelgenerierung: { $valid }

# review
circuitbox-filter = Filter

# review
pause-menu-quit-game = Spiel beenden
# review
pause-menu-quit-game-verification = Spiel beenden? Nicht gespeicherter Fortschritt geht verloren.
# review
round-start-failed =
    Die Runde konnte nicht gestartet werden:
    { $error }

    Deine Spielstände wurden nicht verändert.

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
# review
npc-service-map = Die Kampagnenkarte ist in Abyssal noch nicht umgesetzt.

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

# review
gfx-anti-aliasing = Kantenglättung
# review
gfx-anti-aliasing-tooltip = Glättet die Treppen an Wänden, gedrehten Gegenständen und Schatten. Text und Oberfläche bleiben scharf. Nicht Teil des Originalspiels.
# review
gfx-anti-aliasing-off = Aus
# review
gfx-anti-aliasing-fxaa = FXAA (schnell)
# review
gfx-anti-aliasing-smaa = SMAA (besser)
# review
gfx-world-resolution = Auflösung der Welt
# review
gfx-world-resolution-tooltip = Zeichnet die Welt größer als das Fenster und verkleinert sie: das sauberste Bild, aber bis zu viermal so viel Arbeit für die Grafikkarte. Nicht Teil des Originalspiels.
# review
gfx-world-resolution-window = Wie das Fenster
# review
gfx-mipmaps = Mipmaps
# review
gfx-mipmaps-tooltip = Beruhigt das Flimmern kleiner Details bei entfernter Kamera. Braucht ein Drittel mehr Grafikspeicher. Nicht Teil des Originalspiels.

# review
server-start-failed = Der Server konnte nicht gestartet werden: { $error }

# review
net-mods-code-note = Code in Mods (C#, Lua, WebAssembly) wird nicht installiert und nicht ausgeführt.
# review
net-mods-code-found = Diese Mods enthalten Code, der nicht ausgeführt wird. Dein Spiel kann daher vom Spiel des Servers abweichen: { $mods }
# review
net-mods-other-game = Die Spieldateien des Servers sind nicht dieselben wie deine. Beide brauchen dieselbe Version des Spiels.
# review
net-mods-failed = Die Mod „{ $mod }“ konnte nicht heruntergeladen werden. { $reason }
# review
net-mods-error-disk = Ihre Dateien konnten nicht gelesen oder geschrieben werden.
# review
net-mods-error-large = Sie ist zu groß.
# review
net-mods-error-broken = Was der Server geschickt hat, ist beschädigt oder nicht erlaubt.
# review
net-mods-error-manifest = Sie kann nicht geladen werden.
# review
net-mods-error-plugin = Sie enthält ein Plugin, das ein Server nicht schicken darf.
# review
net-mods-error-hash = Was der Server geschickt hat, ist nicht die Mod, mit der er spielt.
# review
net-mods-content-failed = Das Spiel konnte mit den Mods des Servers nicht geladen werden: { $reason }

# review
server-settings-without-effect = * Hat auf Abyssal-Servern noch keine Wirkung.

# The Workshop in the Mods tab.
# review
workshop-needs-steam = Die Liste beliebter Mods kommt von Steam. Starte Steam und melde dich an, um sie zu sehen.
# review
workshop-nothing-found = Keine Mods passen zu diesen Wörtern.
