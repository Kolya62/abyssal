<div align="center">

# Abyssal

**Una reimplementación del motor de Barotrauma en Rust, escrita desde cero**

Multihilo · Renderizado en GPU con Vulkan · Compatible con el contenido, las partidas guardadas y los mods del original

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white)](../../COPYING)
![Rust 1.100.1+](https://img.shields.io/badge/rust-1.100.1%2B-orange?logo=rust&logoColor=white)
![Languages: Rust · WGSL · Fluent](https://img.shields.io/badge/languages-Rust%20%C2%B7%20WGSL%20%C2%B7%20Fluent-informational)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/platform-Windows-lightgrey?logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nd2hpdGUnIGQ9J00wIDBoMTEuNHYxMS40SDB6TTEyLjYgMEgyNHYxMS40SDEyLjZ6TTAgMTIuNmgxMS40VjI0SDB6TTEyLjYgMTIuNkgyNFYyNEgxMi42eicvPjwvc3ZnPg==)
![Status](https://img.shields.io/badge/status-early%20development-yellow)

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
> **Abyssal no es un juego por sí solo.** No contiene código, gráficos, sonidos, textos ni datos del juego original. Necesitas tu propia copia instalada de **Barotrauma** (versión 1.15.40.0); Abyssal carga todo el contenido desde ella.

## ✨ Objetivos

| | |
|---|---|
| 🎮 **El mismo juego** | Se comporta y se ve como el original: física, IA, interfaz y sonidos. |
| ⚡ **Rápido** | Simulación multihilo y renderizado en GPU (wgpu / Vulkan). |
| 💾 **Partidas en ambos sentidos** | Las partidas guardadas del original se cargan en Abyssal, y viceversa. |
| 🌐 **Multijugador** | Habla el protocolo de red del original, así que puede jugar con clientes originales. |
| 🧩 **Mods** | Paquetes de contenido XML, además de mods de código en C# y Lua. |
| 🌍 **Todos los idiomas** | Los 13 idiomas que admite el original. |

## 🚧 Estado

Abyssal está en **desarrollo temprano**. Hoy ya puedes abrir un submarino en modo de prueba y jugar en él:

- física, agua, oxígeno y presión, fuego, redes eléctricas y máquinas;
- personajes con animación, salud, afecciones e inventario;
- armas, torretas, herramientas de reparación, interfaces de máquinas, fabricadores, sonar;
- la tripulación con órdenes, el chat, la IA de la tripulación, el cableado y las cajas de circuitos;
- la consola de depuración (F3) y la pantalla de carga.

Los niveles, la campaña, el multijugador y los mods de código llegarán más adelante. El estado detallado está en [`HANDOFF.md`](../../HANDOFF.md) y el diseño en [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Compilar y ejecutar

**Necesitas:** la cadena de herramientas estable de [Rust](https://rustup.rs) 1.100.1+, una tarjeta de video compatible con Vulkan, Linux o Windows y tu propia instalación de Barotrauma.

```bash
cargo build --release
```

```bash
# El lanzador (encuentra el juego en tu biblioteca de Steam, o configura ABYSSAL_GAME_DIR)
./target/release/abyssal

# Abrir un submarino en modo de prueba, con el reactor en marcha
./target/release/abyssal play --sub Humpback --reactor-on

# Comprobar tu instalación y todos los paquetes de contenido
./target/release/abyssal check-install
```

Usa `--game-dir <DIR>` o la variable de entorno `ABYSSAL_GAME_DIR` para indicar a Abyssal la carpeta del juego.

## 🤝 Contribuir

Las contribuciones son bienvenidas. Lee [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (requisitos, forma de trabajo, comprobaciones, cómo informar de errores) y [`AGENTS.md`](../../AGENTS.md) (las reglas, incluidas las reglas legales para trabajar con el original). Los informes de errores deben incluir los pasos para reproducirlos.

## ⚖️ Aviso legal

Abyssal es un proyecto de fans no oficial. No está hecho, aprobado ni respaldado por FakeFish, Undertow Games ni Daedalic Entertainment. Barotrauma es una marca registrada de sus respectivos propietarios. Todo el contenido del juego original pertenece a sus propietarios y solo se usa desde la instalación propia del usuario.

## 📄 Licencia

Abyssal es software libre: puedes redistribuirlo y/o modificarlo bajo los términos de la Licencia Pública General de GNU publicada por la Free Software Foundation, ya sea la versión 3 de la licencia o (a tu elección) cualquier versión posterior. Consulta `COPYING` (texto de https://www.gnu.org/licenses/gpl-3.0.txt). Legalmente vale el texto en inglés de la licencia.

Como permiso adicional, Abyssal puede combinarse con el SDK de Steamworks (consulta [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Autores

Consulta [`AUTHORS.md`](../../AUTHORS.md).
