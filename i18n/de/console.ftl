# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (de): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

# review
console-no-tokens = In „{ $line }“ gibt es nichts auszuführen.
# review
console-unknown-command = Unbekannter Befehl „{ $name }“. Gib help ein, um die Liste zu sehen.
# review
console-help-unknown = Es gibt keinen Befehl „{ $name }“.
# review
console-cheat-required = „{ $command }“ ist ein Cheat-Befehl. Schalte Cheats zuerst mit enablecheats ein.
# review
console-cheat-achievements = Cheats schalten Errungenschaften bis zum Neustart des Spiels ab.
# review
console-cheats-enabled = Cheat-Befehle sind an.
# review
console-achievements-off = Errungenschaften sind für den Rest dieser Sitzung aus.
# review
console-not-permitted = Du darfst „{ $name }“ nicht verwenden.
# review
console-sent-to-server = An den Server gesendet: { $line }
# review
console-warning = Warnung: { $text }
# review
console-inner-exception = Ursache: { $text }
# review
console-no-matching-character = Kein Charakter passt.
# review
console-several-characters = Mehrere Charaktere passen. Füge einen Index von 0 bis { $max } hinzu.
# review
console-character-index-range = Index außerhalb des Bereichs. Verwende 0 bis { $max }.
# review
console-character-you = { $name } (du)
# review
console-no-controlled-character = Du steuerst keinen Charakter.
# review
console-give-no-item = Nenne den Gegenstand.
# review
console-item-not-found = Es gibt keinen Gegenstand „{ $item }“.
# review
console-item-did-you-mean = Vielleicht „{ $name }“?
# review
console-item-quote-hint = Namen mit Leerzeichen in Anführungszeichen: spawnitem "{ $name }"
# review
console-item-spawn-failed = Gegenstand konnte nicht erzeugt werden (Argumente: { $args }).
# review
console-spawn-bad-team = „{ $value }“ ist kein Team.
# review
console-spawn-bad-crew-flag = „{ $value }“ ist kein gültiger Wert für „zur Crew“; { $default } wird verwendet.
# review
console-teleport-not-in-round = Teleportieren geht nur während einer Runde.
# review
console-teleport-unknown-location = Unbekanntes Teleportziel „{ $location }“.
# review
console-teleport-no-character = Nichts zu teleportieren; prüfe die Argumente.
# review
console-godmode-on = Gottmodus an für { $name }
# review
console-godmode-off = Gottmodus aus für { $name }
# review
console-affliction-no-strength = Gib eine Stärke für das Leiden an.
# review
console-affliction-unknown = Unbekanntes Leiden „{ $name }“.
# review
console-affliction-bad-strength = „{ $value }“ ist keine gültige Stärke.
# review
console-healed = { $name }: Schaden und häufige Leiden entfernt
# review
console-healed-all = { $name }: alle Leiden entfernt
# review
console-killed = { $name }: getötet
# review
console-freecam-on = Freie Kamera an
# review
console-freecam-off = Freie Kamera aus
# review
console-freecam-lost-character = Zurück zum vorigen Charakter geht nicht: er ist tot oder weg.
# review
console-pause-state = { $paused ->
    [true] Spiel pausiert
   *[false] Spiel fortgesetzt
}
# review
console-pause-multiplayer = Im Mehrspielermodus kann nicht pausiert werden.
# review
console-toggle = { $feature }: { $on ->
    [true] an
   *[false] aus
}
# review
console-bind-missing = Gib eine Taste und einen Befehl an.
# review
console-bind-bad-key = „{ $key }“ ist keine Taste und keine Maustaste.
# review
console-bind-done = { $key } führt jetzt „{ $command }“ aus.
# review
console-bind-duplicate = { $key } führt schon „{ $existing }“ aus; beim Drücken läuft beides.
# review
console-unbind-missing = Gib die Taste an, deren Belegung entfernt werden soll.
# review
console-unbind-done = Tastenbelegung entfernt.
# review
console-savebinds-question = Gespeicherte Tastenbelegungen können die Steuerung erschweren. { $count } Belegung(en) speichern? Y/N
# review
console-savebinds-aborted = Tastenbelegungen nicht gespeichert.
# review
console-prefab-entry = - { $name } ({ $tags }), Verknüpfungen: { $links }
# review
console-savebinds-done = Tastenbelegungen gespeichert.
# review
console-savebinds-failed = Tastenbelegungen konnten nicht gespeichert werden: { $error }
# review
console-dump-failed = { $path } konnte nicht geschrieben werden: { $error }
# review
console-log-folder-failed = Ordner für das Konsolenprotokoll { $path } konnte nicht angelegt werden: { $error }
# review
console-log-write-failed = Konsolenprotokoll { $path } konnte nicht geschrieben werden: { $error }
# review
console-not-available = „{ $command }“ gibt es in Abyssal noch nicht.
# review
console-needs-round = „{ $command }“ geht nur während einer Runde.
# review
console-no-tasks = Keine Hintergrundaufgaben aktiv.
# review
console-no-debug-overlay = Abyssal zeichnet diese Debug-Ansicht noch nicht.
# review
console-objective-usage = Verwendung: objective add|complete|fail|remove <id> [Eltern-id]
# review
console-no-main-menu = Die U-Boot-Ansicht hat kein Hauptmenü, zu dem man zurückkehren kann.
# review
console-kit-missing = Nenne ein Set: k, m, y, u, f9, f10 oder f11.
# review
console-spawn-failed = „{ $name }“ konnte nicht erzeugt werden: { $error }
# review
console-spawn-at-cursor = Noch keine Spawnpunkte: am Mauszeiger erzeugt.
# review
console-clipboard-failed = Zwischenablage nicht verfügbar: { $error }
# review
console-overlay-fps = FPS: { $fps }
# review
console-overlay-physics = Physik: { $rate }
# review
console-debug-wall-damage = Schaden: { $percent } %
# review
console-overlay-frame = Frame: { $avg } ms (max. { $max } ms)
# review
console-feature-los = Sichtlinie
# review
console-feature-lighting = Beleuchtung
# review
console-feature-debugdraw = Debug-Zeichnung
# review
console-feature-debugdrawlos = Sichtlinien-Debug-Zeichnung
# review
console-feature-debugwiring = Verkabelungs-Debugmodus
# review
console-feature-devmode = Entwicklermodus
# review
console-feature-debugdrawlocalization = Textschlüssel-Debug-Zeichnung
# review
console-feature-fpscounter = FPS-Zähler
# review
console-feature-showperf = Leistungsstatistik
# review
console-feature-hudlayoutdebugdraw = HUD-Layout-Debug-Zeichnung
# review
console-feature-interactdebugdraw = Interaktions-Debug-Zeichnung
# review
console-feature-hud = HUD
# review
console-feature-editwater = Wasser bearbeiten
# review
console-feature-editfire = Feuer platzieren
# review
console-feature-verboselogging = Ausführliche Protokollierung
# review
console-feature-godmode-mainsub = Gottmodus des Haupt-U-Boots
# review
console-crewai-enabled = Crew-KI aktiviert
# review
console-crewai-disabled = Crew-KI deaktiviert
# review
console-enemyai-enabled = Monster-KI aktiviert
# review
console-enemyai-disabled = Monster-KI deaktiviert
# review
console-monster-restrictions = Zielbeschränkungen der Monster: { $set }
# review
console-monster-restrictions-bad = „{ $value }“ ist keine Zielbeschränkung (None, PlayerCharacters, PlayerSubmarines, durch Kommas getrennt).

# Video playback (docs/specs/video-playback.md §11.2).
video-open-failed = Das Video { $path } konnte nicht abgespielt werden: { $reason }
video-intro-failed = Das Intro-Video { $path } konnte nicht abgespielt werden; Intro-Videos sind für diese Sitzung ausgeschaltet.
video-dlc-ending-failed = Das Abschlussvideo von Home & Harbor { $path } konnte nicht geladen werden.
video-not-found = Kein Video gefunden unter: { $path }
video-decode-error = Video { $path }: Bild { $frame } konnte nicht dekodiert werden; warte auf das nächste Schlüsselbild.
video-reason-not-found = Datei nicht gefunden
video-reason-container = keine WebM/Matroska-Datei
video-reason-no-video = keine Videospur
video-reason-codec = nicht unterstützter Videocodec { $codec }
video-reason-file-too-large = Datei zu groß
video-reason-picture-too-large = Bild zu groß

# Ballast flora (docs/specs/ballast-flora.md §3.4).
# review
console-ballastflora-infected = Pumpe { $pump } mit { $prefab } in Raum { $hull } infiziert.
# review
console-ballastflora-no-pump = Keine Ballastpumpe ohne Ballastflora zum Infizieren.
# review
console-ballastflora-unknown = Es gibt keine Ballastflora „{ $name }“.
# review
console-ballastflora-growthwarp = Wachstumsbeschleunigung der Ballastflora: Die nächsten { $amount } Zweige wachsen in aufeinanderfolgenden Ticks.
# review
console-ballastflora-usage = Verwendung: ballastflora infect [Kennung] | ballastflora growthwarp [Anzahl]

# Talents and experience (docs/specs/talents/06-ui.md §7).
# review
console-talent-unknown = Talent „{ $name }“ nicht gefunden.
# review
console-talent-given = { $name } hat jetzt das Talent „{ $talent }“.
# review
console-talent-job-unknown = Beruf „{ $name }“ nicht gefunden.
# review
console-talent-no-tree = Der Beruf „{ $name }“ hat keine Talente.
# review
console-experience-missing = Gib eine Menge Erfahrung an.
# review
console-experience-no-info = Dieser Charakter kann keine Erfahrung sammeln.
# review
console-experience-bad = „{ $value }“ ist keine ganze Zahl.
# review
console-experience-given = { $name }: { $amount } Erfahrung erhalten
# review
console-garden-number = Gib eine Zahl an.
# review
console-garden-delay = Pflanzen versuchen alle { $value } s zu wachsen.
# review
console-garden-speed = Pflanzen wachsen { $value }-mal so schnell.
# review
console-garden-health = Gesundheit von { $count } Pflanzen auf { $value } % gesetzt.
# review
console-tainted-no-gene = Unter dem Mauszeiger ist kein genetisches Material.
# review
console-tainted-on = Das genetische Material ist jetzt verunreinigt.
# review
console-tainted-off = Das genetische Material ist jetzt rein.
# review
console-campaign-teleport-on = Teleportieren auf der Kampagnenkarte ist an. Doppelklick auf einen Ort bringt dich dorthin; mit Alt wird er sofort geladen.
# review
console-campaign-teleport-off = Teleportieren auf der Kampagnenkarte ist aus.
# review
console-no-campaign = Es läuft keine Kampagne.
# review
console-server-command = Serverbefehl: { $line }
