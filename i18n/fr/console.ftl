# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (fr): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

# review
console-no-tokens = Rien à exécuter dans « { $line } ».
# review
console-unknown-command = Commande inconnue « { $name } ». Tapez help pour la liste.
# review
console-help-unknown = Aucune commande nommée « { $name } ».
# review
console-cheat-required = « { $command } » est une commande de triche. Activez d’abord la triche avec enablecheats.
# review
console-cheat-achievements = Activer la triche désactive les succès jusqu’au redémarrage du jeu.
# review
console-cheats-enabled = Les commandes de triche sont activées.
# review
console-achievements-off = Les succès sont désactivés pour le reste de cette session.
# review
console-not-permitted = Vous n’avez pas le droit d’utiliser « { $name } ».
# review
console-sent-to-server = Envoyé au serveur : { $line }
# review
console-warning = Avertissement : { $text }
# review
console-inner-exception = Cause : { $text }
# review
console-no-matching-character = Aucun personnage ne correspond.
# review
console-several-characters = Plusieurs personnages correspondent. Ajoutez un indice de 0 à { $max }.
# review
console-character-index-range = Indice hors limites. Utilisez 0 à { $max }.
# review
console-character-you = { $name } (vous)
# review
console-no-controlled-character = Vous ne contrôlez aucun personnage.
# review
console-give-no-item = Indiquez l’objet à donner.
# review
console-item-not-found = Il n’y a pas d’objet « { $item } ».
# review
console-item-did-you-mean = Peut-être « { $name } » ?
# review
console-item-quote-hint = Mettez les noms avec espaces entre guillemets : spawnitem "{ $name }"
# review
console-item-spawn-failed = La création de l’objet a échoué (arguments : { $args }).
# review
console-spawn-bad-team = « { $value } » n’est pas une équipe.
# review
console-spawn-bad-crew-flag = Impossible de lire « { $value } » comme « ajouter à l’équipage » ; { $default } est utilisé.
# review
console-teleport-not-in-round = La téléportation ne fonctionne que pendant une manche.
# review
console-teleport-unknown-location = Lieu de téléportation inconnu « { $location } ».
# review
console-teleport-no-character = Personne à téléporter ; vérifiez les arguments.
# review
console-godmode-on = Mode dieu activé pour { $name }
# review
console-godmode-off = Mode dieu désactivé pour { $name }
# review
console-affliction-no-strength = Indiquez une intensité pour l’affliction.
# review
console-affliction-unknown = Affliction inconnue « { $name } ».
# review
console-affliction-bad-strength = « { $value } » n’est pas une intensité valide.
# review
console-healed = { $name } : dégâts et afflictions courantes retirés
# review
console-healed-all = { $name } : toutes les afflictions retirées
# review
console-killed = { $name } : tué
# review
console-freecam-on = Caméra libre activée
# review
console-freecam-off = Caméra libre désactivée
# review
console-freecam-lost-character = Impossible de revenir au personnage précédent : il est mort ou a disparu.
# review
console-pause-state = { $paused ->
    [true] Jeu en pause
   *[false] Jeu repris
}
# review
console-pause-multiplayer = Impossible de mettre en pause en multijoueur.
# review
console-toggle = { $feature }: { $on ->
    [true] activé
   *[false] désactivé
}
# review
console-bind-missing = Indiquez une touche et une commande.
# review
console-bind-bad-key = « { $key } » n’est ni une touche ni un bouton de souris.
# review
console-bind-done = { $key } exécute maintenant « { $command } ».
# review
console-bind-duplicate = { $key } exécute déjà « { $existing } » ; les deux s’exécuteront.
# review
console-unbind-missing = Indiquez la touche à libérer.
# review
console-unbind-done = Raccourci supprimé.
# review
console-savebinds-question = Enregistrer des raccourcis peut rendre le jeu difficile à contrôler. Enregistrer { $count } raccourci(s) ? Y/N
# review
console-savebinds-aborted = Raccourcis non enregistrés.
# review
console-prefab-entry = - { $name } ({ $tags }), liens : { $links }
# review
console-savebinds-done = Raccourcis enregistrés.
# review
console-savebinds-failed = Impossible d’enregistrer les raccourcis : { $error }
# review
console-dump-failed = Impossible d’écrire { $path } : { $error }
# review
console-log-folder-failed = Impossible de créer le dossier du journal de console { $path } : { $error }
# review
console-log-write-failed = Impossible d’écrire le journal de console { $path } : { $error }
# review
console-not-available = « { $command } » n’est pas encore disponible dans Abyssal.
# review
console-needs-round = « { $command } » ne fonctionne que pendant une manche.
# review
console-no-tasks = Aucune tâche en arrière-plan.
# review
console-no-debug-overlay = Abyssal ne dessine pas encore cette vue de débogage.
# review
console-objective-usage = Utilisation : objective add|complete|fail|remove <id> [id parent]
# review
console-no-main-menu = La vue du sous-marin n’a pas de menu principal où revenir.
# review
console-kit-missing = Indiquez un kit : k, m, y, u, f9, f10 ou f11.
# review
console-spawn-failed = Impossible de faire apparaître « { $name } » : { $error }
# review
console-spawn-at-cursor = Pas encore de points d’apparition : créé au curseur.
# review
console-clipboard-failed = Presse-papiers indisponible : { $error }
# review
console-overlay-fps = IPS : { $fps }
# review
console-overlay-physics = Physique : { $rate }
# review
console-debug-wall-damage = Dégâts : { $percent } %
# review
console-overlay-frame = Image : { $avg } ms (max { $max } ms)
# review
console-feature-los = Ligne de vue
# review
console-feature-lighting = Éclairage
# review
console-feature-debugdraw = Dessin de débogage
# review
console-feature-debugdrawlos = Débogage de la ligne de vue
# review
console-feature-debugwiring = Débogage du câblage
# review
console-feature-devmode = Mode développeur
# review
console-feature-debugdrawlocalization = Débogage des clés de texte
# review
console-feature-fpscounter = Compteur d’IPS
# review
console-feature-showperf = Statistiques de performance
# review
console-feature-hudlayoutdebugdraw = Débogage de la disposition du HUD
# review
console-feature-interactdebugdraw = Débogage des interactions
# review
console-feature-hud = HUD
# review
console-feature-editwater = Édition de l’eau
# review
console-feature-editfire = Placement du feu
# review
console-feature-verboselogging = Journal détaillé
# review
console-feature-godmode-mainsub = Mode dieu du sous-marin principal
# review
console-crewai-enabled = IA de l’équipage activée
# review
console-crewai-disabled = IA de l’équipage désactivée
# review
console-enemyai-enabled = IA des monstres activée
# review
console-enemyai-disabled = IA des monstres désactivée
# review
console-monster-restrictions = Restrictions de ciblage des monstres : { $set }
# review
console-monster-restrictions-bad = « { $value } » n’est pas une restriction de ciblage (None, PlayerCharacters, PlayerSubmarines, séparées par des virgules).

# Video playback (docs/specs/video-playback.md §11.2).
video-open-failed = Impossible de lire la vidéo { $path } : { $reason }
video-intro-failed = La lecture de la vidéo d'introduction { $path } a échoué ; les vidéos d'introduction sont désactivées pour cette session.
video-dlc-ending-failed = Impossible de charger la vidéo de fin de Home & Harbor { $path }.
video-not-found = Aucune vidéo trouvée à : { $path }
video-decode-error = Vidéo { $path } : l'image { $frame } n'a pas pu être décodée ; attente de la prochaine image clé.
video-reason-not-found = fichier introuvable
video-reason-container = pas un fichier WebM/Matroska
video-reason-no-video = aucune piste vidéo
video-reason-codec = codec vidéo non pris en charge { $codec }
video-reason-file-too-large = fichier trop volumineux
video-reason-picture-too-large = image trop grande

# Ballast flora (docs/specs/ballast-flora.md §3.4).
# review
console-ballastflora-infected = Pompe { $pump } infectée par { $prefab } dans la salle { $hull }.
# review
console-ballastflora-no-pump = Aucune pompe de ballast sans flore de ballast à infecter.
# review
console-ballastflora-unknown = Il n’existe pas de flore de ballast « { $name } ».
# review
console-ballastflora-growthwarp = Croissance accélérée de la flore de ballast : les { $amount } prochaines branches poussent à des ticks consécutifs.
# review
console-ballastflora-usage = Utilisation : ballastflora infect [identifiant] | ballastflora growthwarp [nombre]

# Talents and experience (docs/specs/talents/06-ui.md §7).
# review
console-talent-unknown = Talent « { $name } » introuvable.
# review
console-talent-given = { $name } a maintenant le talent « { $talent } ».
# review
console-talent-job-unknown = Métier « { $name } » introuvable.
# review
console-talent-no-tree = Le métier « { $name } » n'a pas de talents.
# review
console-experience-missing = Indiquez une quantité d'expérience.
# review
console-experience-no-info = Ce personnage ne peut pas gagner d'expérience.
# review
console-experience-bad = « { $value } » n'est pas un nombre entier.
# review
console-experience-given = { $name } : { $amount } d'expérience ajoutée
# review
console-garden-number = Indiquez un nombre.
# review
console-garden-delay = Les plantes tentent de pousser toutes les { $value } s.
# review
console-garden-speed = Les plantes poussent { $value } fois plus vite.
# review
console-garden-health = Santé de { $count } plantes réglée à { $value } %.
# review
console-tainted-no-gene = Aucun matériel génétique sous le curseur.
# review
console-tainted-on = Le matériel génétique est maintenant altéré.
# review
console-tainted-off = Le matériel génétique est maintenant sain.
# review
console-campaign-teleport-on = La téléportation sur la carte de campagne est activée. Double-cliquez sur un lieu pour y aller ; avec Alt, il est chargé aussitôt.
# review
console-campaign-teleport-off = La téléportation sur la carte de campagne est désactivée.
# review
console-no-campaign = Il n'y a pas de campagne.
# review
console-server-command = Commande au serveur : { $line }
