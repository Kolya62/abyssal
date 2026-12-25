# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (es-419): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

# review
console-no-tokens = No hay nada que ejecutar en «{ $line }».
# review
console-unknown-command = Comando desconocido «{ $name }». Escribe help para ver la lista.
# review
console-help-unknown = No existe el comando «{ $name }».
# review
console-cheat-required = «{ $command }» es un comando de trucos. Activa primero los trucos con enablecheats.
# review
console-cheat-achievements = Activar los trucos desactiva los logros hasta reiniciar el juego.
# review
console-cheats-enabled = Comandos de trucos activados.
# review
console-achievements-off = Los logros quedan desactivados el resto de la sesión.
# review
console-not-permitted = No tienes permiso para usar «{ $name }».
# review
console-sent-to-server = Enviado al servidor: { $line }
# review
console-warning = Aviso: { $text }
# review
console-inner-exception = Causa: { $text }
# review
console-no-matching-character = Ningún personaje coincide.
# review
console-several-characters = Coinciden varios personajes. Añade un índice de 0 a { $max } para elegir.
# review
console-character-index-range = Índice fuera de rango. Usa de 0 a { $max }.
# review
console-character-you = { $name } (tú)
# review
console-no-controlled-character = No controlas a ningún personaje.
# review
console-give-no-item = Indica el objeto que quieres dar.
# review
console-item-not-found = No existe el objeto «{ $item }».
# review
console-item-did-you-mean = ¿Quizá «{ $name }»?
# review
console-item-quote-hint = Pon entre comillas los nombres con espacios: spawnitem "{ $name }"
# review
console-item-spawn-failed = No se pudo crear el objeto (argumentos: { $args }).
# review
console-spawn-bad-team = «{ $value }» no es un equipo.
# review
console-spawn-bad-crew-flag = No se pudo leer «{ $value }» como «añadir a la tripulación»; se usa { $default }.
# review
console-teleport-not-in-round = La teletransportación solo funciona durante una ronda.
# review
console-teleport-unknown-location = Destino de teletransporte desconocido «{ $location }».
# review
console-teleport-no-character = Nadie a quien teletransportar; revisa los argumentos.
# review
console-godmode-on = Modo dios activado para { $name }
# review
console-godmode-off = Modo dios desactivado para { $name }
# review
console-affliction-no-strength = Indica la intensidad de la afección.
# review
console-affliction-unknown = Afección desconocida «{ $name }».
# review
console-affliction-bad-strength = «{ $value }» no es una intensidad válida.
# review
console-healed = { $name }: daño y afecciones comunes eliminados
# review
console-healed-all = { $name }: todas las afecciones eliminadas
# review
console-killed = { $name }: muerto
# review
console-freecam-on = Cámara libre activada
# review
console-freecam-off = Cámara libre desactivada
# review
console-freecam-lost-character = No se puede volver al personaje anterior: ha muerto o ya no está.
# review
console-pause-state = { $paused ->
    [true] Juego en pausa
   *[false] Juego reanudado
}
# review
console-pause-multiplayer = No se puede pausar en multijugador.
# review
console-toggle = { $feature }: { $on ->
    [true] sí
   *[false] no
}
# review
console-bind-missing = Indica una tecla y un comando.
# review
console-bind-bad-key = «{ $key }» no es una tecla ni un botón del mouse.
# review
console-bind-done = { $key } ahora ejecuta «{ $command }».
# review
console-bind-duplicate = { $key } ya ejecuta «{ $existing }»; al pulsarla se ejecutarán ambos.
# review
console-unbind-missing = Indica la tecla que quieres liberar.
# review
console-unbind-done = Asignación de tecla eliminada.
# review
console-savebinds-question = Guardar asignaciones de teclas puede dificultar el control del juego. ¿Guardar { $count } asignación(es)? Y/N
# review
console-savebinds-aborted = Asignaciones de teclas no guardadas.
# review
console-prefab-entry = - { $name } ({ $tags }), enlaces: { $links }
# review
console-savebinds-done = Asignaciones de teclas guardadas.
# review
console-savebinds-failed = No se pudieron guardar las asignaciones de teclas: { $error }
# review
console-dump-failed = No se pudo escribir { $path }: { $error }
# review
console-log-folder-failed = No se pudo crear la carpeta del registro de consola { $path }: { $error }
# review
console-log-write-failed = No se pudo escribir el registro de consola { $path }: { $error }
# review
console-not-available = «{ $command }» aún no está disponible en Abyssal.
# review
console-needs-round = «{ $command }» solo funciona durante una ronda.
# review
console-no-tasks = No hay tareas en segundo plano.
# review
console-no-debug-overlay = Abyssal aún no dibuja esta vista de depuración.
# review
console-objective-usage = Uso: objective add|complete|fail|remove <id> [id padre]
# review
console-no-main-menu = La vista del submarino no tiene menú principal al que volver.
# review
console-kit-missing = Indica un kit: k, m, y, u, f9, f10 o f11.
# review
console-spawn-failed = No se pudo crear «{ $name }»: { $error }
# review
console-spawn-at-cursor = Aún no hay puntos de aparición: creado en el cursor.
# review
console-clipboard-failed = No se pudo usar el portapapeles: { $error }
# review
console-overlay-fps = FPS: { $fps }
# review
console-overlay-physics = Física: { $rate }
# review
console-debug-wall-damage = Daño: { $percent }%
# review
console-overlay-frame = Fotograma: { $avg } ms (máx. { $max } ms)
# review
console-feature-los = Línea de visión
# review
console-feature-lighting = Iluminación
# review
console-feature-debugdraw = Dibujo de depuración
# review
console-feature-debugdrawlos = Depuración de la línea de visión
# review
console-feature-debugwiring = Depuración del cableado
# review
console-feature-devmode = Modo desarrollador
# review
console-feature-debugdrawlocalization = Depuración de claves de texto
# review
console-feature-fpscounter = Contador de FPS
# review
console-feature-showperf = Estadísticas de rendimiento
# review
console-feature-hudlayoutdebugdraw = Depuración del diseño del HUD
# review
console-feature-interactdebugdraw = Depuración de interacciones
# review
console-feature-hud = HUD
# review
console-feature-editwater = Edición de agua
# review
console-feature-editfire = Colocación de fuego
# review
console-feature-verboselogging = Registro detallado
# review
console-feature-godmode-mainsub = Modo dios del submarino principal
# review
console-crewai-enabled = IA de la tripulación activada
# review
console-crewai-disabled = IA de la tripulación desactivada
# review
console-enemyai-enabled = IA de los monstruos activada
# review
console-enemyai-disabled = IA de los monstruos desactivada
# review
console-monster-restrictions = Restricciones de objetivos de los monstruos: { $set }
# review
console-monster-restrictions-bad = "{ $value }" no es una restricción de objetivos (usa None, PlayerCharacters, PlayerSubmarines separadas por comas).

# Video playback (docs/specs/video-playback.md §11.2).
video-open-failed = No se pudo reproducir el video { $path }: { $reason }
video-intro-failed = No se pudo reproducir el video de introducción { $path }; los videos de introducción quedan desactivados en esta sesión.
video-dlc-ending-failed = No se pudo cargar el video final de Home & Harbor { $path }.
video-not-found = No se encontró ningún video en: { $path }
video-decode-error = Video { $path }: no se pudo decodificar el fotograma { $frame }; esperando el siguiente fotograma clave.
video-reason-not-found = no se encontró el archivo
video-reason-container = no es un archivo WebM/Matroska
video-reason-no-video = no hay pista de video
video-reason-codec = códec de video no compatible { $codec }
video-reason-file-too-large = archivo demasiado grande
video-reason-picture-too-large = imagen demasiado grande

# Ballast flora (docs/specs/ballast-flora.md §3.4).
# review
console-ballastflora-infected = Bomba { $pump } infectada con { $prefab } en el compartimento { $hull }.
# review
console-ballastflora-no-pump = No hay ninguna bomba de lastre sin flora de lastre para infectar.
# review
console-ballastflora-unknown = No existe la flora de lastre "{ $name }".
# review
console-ballastflora-growthwarp = Crecimiento acelerado de la flora de lastre: las próximas { $amount } ramas crecen en ticks consecutivos.
# review
console-ballastflora-usage = Uso: ballastflora infect [identificador] | ballastflora growthwarp [cantidad]

# Talents and experience (docs/specs/talents/06-ui.md §7).
# review
console-talent-unknown = No se ha encontrado el talento «{ $name }».
# review
console-talent-given = { $name } tiene ahora el talento «{ $talent }».
# review
console-talent-job-unknown = No se ha encontrado el trabajo «{ $name }».
# review
console-talent-no-tree = El trabajo «{ $name }» no tiene talentos.
# review
console-experience-missing = Indica una cantidad de experiencia.
# review
console-experience-no-info = Este personaje no puede ganar experiencia.
# review
console-experience-bad = «{ $value }» no es un número entero.
# review
console-experience-given = { $name }: { $amount } de experiencia añadida
# review
console-garden-number = Indica un número.
# review
console-garden-delay = Las plantas intentan crecer cada { $value } s.
# review
console-garden-speed = Las plantas crecen { $value } veces más rápido.
# review
console-garden-health = Salud de { $count } plantas ajustada al { $value } %.
# review
console-tainted-no-gene = No hay material genético bajo el cursor.
# review
console-tainted-on = El material genético ahora está contaminado.
# review
console-tainted-off = El material genético ahora está limpio.
# review
console-campaign-teleport-on = El teletransporte en el mapa de la campaña está activado. Haz doble clic en un lugar para ir allí; con Alt se carga de inmediato.
# review
console-campaign-teleport-off = El teletransporte en el mapa de la campaña está desactivado.
# review
console-no-campaign = No hay ninguna campaña.
# review
console-server-command = Comando para el servidor: { $line }
