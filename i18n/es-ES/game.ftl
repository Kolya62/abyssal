# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (es-ES).

# review
menu-version = Abyssal { $version } (juego { $game })
# review
menu-disclaimer = Abyssal es una reimplementación no oficial del motor del juego. Necesita tu propia copia del juego original.
# review
menu-not-implemented = Aún no implementado
# review
settings-remote-content = Cargar noticias de la web del juego
# review
settings-remote-content-tooltip = Muestra la columna de noticias del menú principal y usa la lista de servidores de spam de la web del juego. Desactivado por defecto: Abyssal no contacta con ningún servidor sin tu permiso.
# review
settings-use-steam = Usar Steam
# review
settings-use-steam-tooltip = Hace falta para los logros, los servidores públicos, los amigos y los servidores de otros jugadores. Mientras Steam está en marcha, muestra que estás jugando y cuenta el tiempo. Si está desactivado, Abyssal no carga Steam y te unes a los servidores por su dirección.
# review
settings-achievements = Logros de Steam
# review
settings-achievements-tooltip = Abyssal comunica a Steam tus logros y cifras como los kilómetros recorridos. Para ello, Steam se inicia junto con el juego. Si está desactivado, Steam no se entera de nada y solo se inicia al abrir las pantallas de multijugador. Después de usar trucos no hay logros hasta que reinicies el juego.
# review
steam-off-by-setting = Steam está desactivado en los ajustes: sin servidores públicos ni amigos. Puedes unirte por dirección.
# review
steam-off-no-library = Esta copia del juego no tiene biblioteca de Steam para este sistema: sin servidores públicos ni amigos. Puedes unirte por dirección.
# review
steam-off-failed = No se ha podido iniciar Steam: sin servidores públicos ni amigos. Puedes unirte por dirección.
# review
steam-off-logged-off = No has iniciado sesión en Steam: sin servidores públicos ni amigos. Puedes unirte por dirección.
# review
settings-recommended = { $name } (recomendado)
# review
settings-texture-compression-tooltip = Las texturas ocupan entonces cerca de una cuarta parte de la memoria gráfica, sin diferencia visible. Las copias comprimidas se crean en segundo plano: el ahorro se nota desde el siguiente inicio.

# review
support-title = Apoya al autor (USDT)
# review
support-copy = Haz clic para copiar la dirección
# review
support-warning = Envía solo USDT y solo por la red indicada junto a la dirección. Otras monedas o redes se perderán.

# review
mods-folder-readonly = Abyssal no modifica la carpeta del juego. Hazlo en el juego original o en tu gestor de archivos.
# review
mods-code-not-supported = Este mod contiene código C#. Abyssal aún no lo ejecuta: solo se cargan sus archivos de contenido.
# review
mods-code-off = Este mod contiene scripts Lua que no se ejecutan. Se pueden activar en el lanzador, en Mods.
# review
mods-code-on = Los scripts Lua de este mod se ejecutan.

# review
view-biome-unknown = Bioma desconocido «{ $biome }». Identificadores de generación de nivel válidos: { $valid }

# review
circuitbox-filter = Filtro

# review
pause-menu-quit-game = Salir del juego
# review
pause-menu-quit-game-verification = ¿Salir del juego? Se perderá el progreso no guardado.
# review
round-start-failed =
    No se ha podido iniciar la ronda:
    { $error }

    Tus partidas guardadas no se han modificado.

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
# review
npc-service-map = El mapa de campaña aún no está implementado en Abyssal.

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

# review
gfx-anti-aliasing = Suavizado de bordes
# review
gfx-anti-aliasing-tooltip = Suaviza los bordes dentados de paredes, objetos girados y sombras. El texto y la interfaz se mantienen nítidos. No forma parte del juego original.
# review
gfx-anti-aliasing-off = Desactivado
# review
gfx-anti-aliasing-fxaa = FXAA (rápido)
# review
gfx-anti-aliasing-smaa = SMAA (mejor)
# review
gfx-world-resolution = Resolución del mundo
# review
gfx-world-resolution-tooltip = Dibuja el mundo más grande que la ventana y lo reduce: la imagen más limpia, pero hasta cuatro veces más trabajo para la tarjeta gráfica. No forma parte del juego original.
# review
gfx-world-resolution-window = Como la ventana
# review
gfx-mipmaps = Mipmaps
# review
gfx-mipmaps-tooltip = Calma el parpadeo de los detalles pequeños cuando la cámara está lejos. Usa un tercio más de memoria gráfica. No forma parte del juego original.

# review
server-start-failed = No se ha podido iniciar el servidor: { $error }

# review
net-mods-code-note = El código de los mods (C#, Lua, WebAssembly) no se instala ni se ejecuta.
# review
net-mods-code-found = Estos mods contienen código que no se ejecutará, por lo que tu partida puede diferir de la del servidor: { $mods }
# review
net-mods-other-game = Los archivos del juego del servidor no son iguales a los tuyos. Ambos necesitan la misma versión del juego.
# review
net-mods-failed = No se ha podido descargar el mod «{ $mod }». { $reason }
# review
net-mods-error-disk = No se han podido leer o escribir sus archivos.
# review
net-mods-error-large = Es demasiado grande.
# review
net-mods-error-broken = Lo que ha enviado el servidor está dañado o no está permitido.
# review
net-mods-error-manifest = No se puede cargar.
# review
net-mods-error-plugin = Contiene un plugin, que un servidor no debe enviar.
# review
net-mods-error-hash = Lo que ha enviado el servidor no es el mod que utiliza.
# review
net-mods-content-failed = No se ha podido cargar el juego con los mods del servidor: { $reason }

# review
server-settings-without-effect = * Aún no tiene efecto en los servidores de Abyssal.

# The Workshop in the Mods tab.
# review
workshop-needs-steam = La lista de mods populares viene de Steam. Abre Steam e inicia sesión para verla.
# review
workshop-nothing-found = Ningún mod coincide con estas palabras.
