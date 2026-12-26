<div align="center">

# Abyssal

**Una reimplementación del motor de Barotrauma en Rust, escrita desde cero**

Multihilo · Renderizado en GPU con Vulkan · Compatible con el contenido, las partidas guardadas y los mods del original

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white)](../../COPYING)
![Rust 1.100.1+](https://img.shields.io/badge/rust-1.100.1%2B-orange?logo=rust&logoColor=white)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/platform-Windows-lightgrey?logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nd2hpdGUnIGQ9J00wIDBoMTEuNHYxMS40SDB6TTEyLjYgMEgyNHYxMS40SDEyLjZ6TTAgMTIuNmgxMS40VjI0SDB6TTEyLjYgMTIuNkgyNFYyNEgxMi42eicvPjwvc3ZnPg==)
![macOS](https://img.shields.io/badge/platform-macOS-lightgrey?logo=apple&logoColor=white)
![FreeBSD](https://img.shields.io/badge/platform-FreeBSD-lightgrey?logo=freebsd&logoColor=white)
![Status](https://img.shields.io/badge/status-in%20development-yellow)

[English](../../README.md) ·
[Deutsch](README.de.md) ·
[Español (España)](README.es-ES.md) ·
**Español (Latinoamérica)** ·
[Français](README.fr.md) ·
[日本語](README.ja.md) ·
[한국어](README.ko.md) ·
[Polski](README.pl.md) ·
[Português (Brasil)](README.pt-BR.md) ·
[Русский](README.ru.md) ·
[Türkçe](README.tr.md) ·
[简体中文](README.zh-Hans.md) ·
[繁體中文](README.zh-Hant.md)

</div>

---

> [!NOTE]
> Esto es una traducción. La versión de referencia es el [README en inglés](../../README.md).

> [!IMPORTANT]
> **Abyssal no es un juego por sí solo.** No contiene código, gráficos, sonidos, textos ni datos del juego original. Necesitas tu propia copia instalada de **Barotrauma** (versión 1.15.41.0 o 1.15.40.0); Abyssal carga todo el contenido desde ella.

## ✨ Objetivos

| | |
|---|---|
| 🎮 **El mismo juego** | Se comporta y se ve como el original: física, IA, interfaz y sonidos. |
| ⚡ **Rápido** | Simulación multihilo y renderizado en GPU (wgpu / Vulkan). |
| 💾 **Partidas en ambos sentidos** | Las partidas guardadas del original se cargan en Abyssal, y viceversa. |
| 🌐 **Multijugador** | Habla el protocolo de red del original, así que puede jugar con clientes originales. |
| 🧩 **Mods** | Paquetes de contenido, mods de Lua y C# para LuaCs y mods en Rust propios de Abyssal. |
| 🌍 **Todos los idiomas** | Los 13 idiomas que admite el original. |

## 🚧 Estado

Abyssal está **en desarrollo** y los paquetes para Linux, Windows, macOS y FreeBSD están en la [página de versiones](https://github.com/Kolya62/abyssal/releases). La mayor parte del juego ya está, pero mucho solo se ha comprobado con pruebas y partidas cortas, no jugando durante horas.

**Qué funciona**

- La campaña para un jugador de principio a fin: niveles, misiones, puestos avanzados, IA de la tripulación y de los enemigos, talentos y partidas guardadas en ambos sentidos.
- El DLC Home & Harbor, si tu instalación lo incluye. Nadie lo ha completado todavía.
- Multijugador con clientes y servidores originales de la misma versión del juego: sandbox, misiones y campaña. Puedes crear la partida desde el juego, iniciar un servidor en el lanzador o ejecutarlo sin ventana.
- Mods: paquetes de contenido, mods de Lua y C# para LuaCs y mods en Rust propios de Abyssal. Entre los probados están Real Sonar y Neurotrauma.
- El editor de submarinos y un editor de personajes más sencillo que el del original, y los mods populares del Workshop si tu copia del juego tiene una biblioteca de Steam para tu sistema.
- Los logros de Steam, en solitario y en servidores, si hay una biblioteca de Steam para tu sistema. Uno se obtuvo con una cuenta real; los demás solo se comprobaron con pruebas. Se pueden desactivar en la configuración.

**Qué falta**

- En el editor de personajes: crear uno desde cero y mover las animaciones con el ratón. Publicar en el Workshop.
- Algunos mods: Soundproof Walls 2.0 no funciona y Enhanced Immersion solo en parte.
- Los paquetes para macOS, FreeBSD y ARM64 se compilan, pero nadie los ha probado.

Los mods con código están desactivados hasta que los actives en el lanzador. Un mod de C# puede hacer en tu computadora todo lo que puedes hacer tú, así que activa solo aquellos en cuyos autores confíes.

El estado detallado está en [`HANDOFF.md`](../../HANDOFF.md) y el diseño en [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Compilar y ejecutar

**Necesitas:** la cadena de herramientas estable de [Rust](https://rustup.rs) 1.100.1+, una tarjeta de video compatible con Vulkan, Linux o Windows y tu propia instalación de Barotrauma.

En Linux hacen falta un compilador de C y las cabeceras de ALSA y zlib (Debian y Ubuntu: `sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`); en Windows, las herramientas de C++ de Visual Studio.

```bash
cargo build --release
```

```bash
# El lanzador (encuentra el juego en tu biblioteca de Steam, o configura ABYSSAL_GAME_DIR)
./target/release/abyssal

# El juego sin el lanzador
./target/release/abyssal play

# Abrir un submarino en modo de prueba, con el reactor en marcha
./target/release/abyssal play --sub Humpback --reactor-on

# Comprobar tu instalación y todos los paquetes de contenido
./target/release/abyssal check-install

# Un servidor sin ventana
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

Usa `--game-dir <DIR>` o la variable de entorno `ABYSSAL_GAME_DIR` para indicar a Abyssal la carpeta del juego.

La versión de Windows del juego no incluye una biblioteca de Steam para Linux. Para usar Steam en Linux con ella, copia `libsteam_api64.so` de la versión de Linux del juego en `~/.local/share/abyssal/steam`.

Los mods de C# necesitan además el entorno de ejecución de .NET 8 y los ensamblados de Abyssal para ellos. Este comando los compila y requiere el SDK de .NET 8:

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 Contribuir

Las contribuciones son bienvenidas. Lee [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (requisitos, forma de trabajo, comprobaciones, cómo informar de errores) y [`AGENTS.md`](../../AGENTS.md) (las reglas, incluidas las reglas legales para trabajar con el original). Los informes de errores deben incluir los pasos para reproducirlos.

## ⚖️ Aviso legal

Abyssal es un proyecto de fans no oficial. No está hecho, aprobado ni respaldado por FakeFish, Undertow Games ni Daedalic Entertainment. Barotrauma es una marca registrada de sus respectivos propietarios. Todo el contenido del juego original pertenece a sus propietarios y solo se usa desde la instalación propia del usuario.

## 📄 Licencia

Abyssal es software libre: puedes redistribuirlo y/o modificarlo bajo los términos de la Licencia Pública General de GNU publicada por la Free Software Foundation, ya sea la versión 3 de la licencia o (a tu elección) cualquier versión posterior. Consulta `COPYING` (texto de https://www.gnu.org/licenses/gpl-3.0.txt). Legalmente vale el texto en inglés de la licencia.

Como permiso adicional, Abyssal puede combinarse con el SDK de Steamworks (consulta [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Autores

Consulta [`AUTHORS.md`](../../AUTHORS.md).
