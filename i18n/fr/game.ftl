# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (fr).

# review
menu-version = Abyssal { $version } (jeu { $game })
# review
menu-disclaimer = Abyssal est une réimplémentation non officielle du moteur du jeu. Il nécessite votre propre copie du jeu original.
# review
menu-not-implemented = Pas encore implémenté
# review
settings-remote-content = Charger les actualités du site du jeu
# review
settings-remote-content-tooltip = Affiche la colonne d'actualités du menu principal et utilise la liste de serveurs indésirables du site du jeu. Désactivé par défaut : Abyssal ne contacte aucun serveur sans votre accord.
# review
settings-use-steam = Utiliser Steam
# review
settings-use-steam-tooltip = Nécessaire pour les succès, les serveurs publics, les amis et les serveurs d'autres joueurs. Tant que Steam est lancé, il indique que vous jouez et compte le temps. Désactivé, Abyssal ne charge pas Steam du tout et vous rejoignez les serveurs par leur adresse.
# review
settings-achievements = Succès Steam
# review
settings-achievements-tooltip = Abyssal transmet à Steam vos succès et des chiffres comme les kilomètres parcourus. Pour cela, Steam démarre avec le jeu. Désactivé, Steam n'en sait rien et ne démarre que lorsque vous ouvrez les écrans multijoueur. Après l'utilisation de codes de triche, il n'y a plus de succès jusqu'au redémarrage du jeu.
# review
steam-off-by-setting = Steam est désactivé dans les paramètres : pas de serveurs publics ni d'amis. Vous pouvez rejoindre par adresse.
# review
steam-off-no-library = Cette copie du jeu n'a pas de bibliothèque Steam pour ce système : pas de serveurs publics ni d'amis. Vous pouvez rejoindre par adresse.
# review
steam-off-failed = Impossible de démarrer Steam : pas de serveurs publics ni d'amis. Vous pouvez rejoindre par adresse.
# review
steam-off-logged-off = Vous n'êtes pas connecté à Steam : pas de serveurs publics ni d'amis. Vous pouvez rejoindre par adresse.
# review
settings-recommended = { $name } (recommandé)
# review
settings-texture-compression-tooltip = Les textures occupent alors environ un quart de la mémoire vidéo, sans différence visible. Les copies compressées sont créées en arrière-plan : le gain apparaît au prochain démarrage.

# review
support-title = Soutenir l'auteur (USDT)
# review
support-copy = Cliquez pour copier l'adresse
# review
support-warning = Envoyez uniquement des USDT, et uniquement sur le réseau indiqué à côté de l'adresse. Toute autre cryptomonnaie ou tout autre réseau sera perdu.

# review
mods-folder-readonly = Abyssal ne modifie pas le dossier du jeu. Faites-le dans le jeu original ou dans votre gestionnaire de fichiers.
# review
mods-code-not-supported = Ce mod contient du code C#. Abyssal ne l'exécute pas encore : seuls ses fichiers de contenu sont chargés.
# review
mods-code-off = Ce mod contient des scripts Lua qui ne s'exécutent pas. Vous pouvez les activer dans le lanceur, sous Mods.
# review
mods-code-on = Les scripts Lua de ce mod s'exécutent.

# review
view-biome-unknown = Biome inconnu « { $biome } ». Identifiants de génération de niveau valides : { $valid }

# review
circuitbox-filter = Filtre

# review
pause-menu-quit-game = Quitter le jeu
# review
pause-menu-quit-game-verification = Quitter le jeu ? La progression non sauvegardée sera perdue.
# review
round-start-failed =
    La manche n'a pas pu démarrer :
    { $error }

    Tes sauvegardes n'ont pas été modifiées.

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
# review
npc-service-map = La carte de campagne n'est pas encore implémentée dans Abyssal.

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

# review
gfx-anti-aliasing = Anticrénelage
# review
gfx-anti-aliasing-tooltip = Lisse les bords en escalier des murs, des objets tournés et des ombres. Le texte et l’interface restent nets. Absent du jeu d’origine.
# review
gfx-anti-aliasing-off = Désactivé
# review
gfx-anti-aliasing-fxaa = FXAA (rapide)
# review
gfx-anti-aliasing-smaa = SMAA (meilleur)
# review
gfx-world-resolution = Résolution du monde
# review
gfx-world-resolution-tooltip = Dessine le monde plus grand que la fenêtre puis le réduit : l’image la plus propre, mais jusqu’à quatre fois plus de travail pour la carte graphique. Absent du jeu d’origine.
# review
gfx-world-resolution-window = Comme la fenêtre
# review
gfx-mipmaps = Mipmaps
# review
gfx-mipmaps-tooltip = Calme le scintillement des petits détails quand la caméra est éloignée. Utilise un tiers de mémoire graphique en plus. Absent du jeu d’origine.

# review
server-start-failed = Impossible de démarrer le serveur : { $error }

# review
net-mods-code-note = Le code des mods (C#, Lua, WebAssembly) n’est ni installé ni exécuté.
# review
net-mods-code-found = Ces mods contiennent du code qui ne sera pas exécuté ; votre partie peut donc différer de celle du serveur : { $mods }
# review
net-mods-other-game = Les fichiers de jeu du serveur ne sont pas les mêmes que les vôtres. Il faut la même version du jeu des deux côtés.
# review
net-mods-failed = Le mod « { $mod } » n’a pas pu être téléchargé. { $reason }
# review
net-mods-error-disk = Ses fichiers n’ont pas pu être lus ou écrits.
# review
net-mods-error-large = Il est trop volumineux.
# review
net-mods-error-broken = Ce que le serveur a envoyé est endommagé ou interdit.
# review
net-mods-error-manifest = Il ne peut pas être chargé.
# review
net-mods-error-plugin = Il contient un plugin, qu’un serveur ne doit pas envoyer.
# review
net-mods-error-hash = Ce que le serveur a envoyé n’est pas le mod qu’il utilise.
# review
net-mods-content-failed = Le jeu n’a pas pu être chargé avec les mods du serveur : { $reason }

# review
server-settings-without-effect = * Pas encore d'effet sur les serveurs Abyssal.

# The Workshop in the Mods tab.
# review
workshop-needs-steam = La liste des mods populaires vient de Steam. Lancez Steam et connectez-vous pour la voir.
# review
workshop-nothing-found = Aucun mod ne correspond à ces mots.
