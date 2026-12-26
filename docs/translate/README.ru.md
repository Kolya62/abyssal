<div align="center">

# Abyssal

**Реализация движка Barotrauma на Rust с нуля**

Многопоточность · Рендеринг на GPU через Vulkan · Совместимость с контентом, сохранениями и модами оригинала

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
[Español (Latinoamérica)](README.es-419.md) ·
[Français](README.fr.md) ·
[日本語](README.ja.md) ·
[한국어](README.ko.md) ·
[Polski](README.pl.md) ·
[Português (Brasil)](README.pt-BR.md) ·
**Русский** ·
[Türkçe](README.tr.md) ·
[简体中文](README.zh-Hans.md) ·
[繁體中文](README.zh-Hant.md)

</div>

---

> [!NOTE]
> Это перевод. Основная версия — [README на английском](../../README.md).

> [!IMPORTANT]
> **Abyssal — не самостоятельная игра.** В нём нет кода, графики, звуков, текстов и данных оригинальной игры. Нужна ваша собственная установленная **Barotrauma** (версия 1.15.41.0 или 1.15.40.0): весь контент Abyssal берёт из неё.

## ✨ Цели

| | |
|---|---|
| 🎮 **Та же игра** | Ведёт себя и выглядит как оригинал: физика, ИИ, интерфейс и звуки. |
| ⚡ **Быстро** | Многопоточная симуляция и рендеринг на GPU (wgpu / Vulkan). |
| 💾 **Сохранения в обе стороны** | Сохранения оригинала загружаются в Abyssal, и наоборот. |
| 🌐 **Мультиплеер** | Говорит на сетевом протоколе оригинала, поэтому может играть с оригинальными клиентами. |
| 🧩 **Моды** | Пакеты контента, моды на Lua и C# для LuaCs и собственные моды Abyssal на Rust. |
| 🌍 **Все языки** | 13 языков, которые поддерживает оригинал. |

## 🚧 Состояние

Abyssal **в разработке**, сборки для Linux, Windows, macOS и FreeBSD лежат на [странице релизов](https://github.com/Kolya62/abyssal/releases). Большая часть игры уже есть, но многое проверено только тестами и короткими запусками, а не долгой игрой.

**Что работает**

- Одиночная кампания от начала до конца: уровни, задания, аванпосты, ИИ экипажа и врагов, таланты, сохранения в обе стороны.
- DLC Home & Harbor, если оно есть в вашей установке. Целиком его ещё никто не прошёл.
- Мультиплеер с оригинальными клиентами и серверами той же версии игры: песочница, задания и кампания. Сервер можно создать из игры, запустить в лаунчере или без окна.
- Моды: пакеты контента, моды на Lua и C# для LuaCs и собственные моды Abyssal на Rust. Среди проверенных — Real Sonar и Neurotrauma.
- Редактор подлодок и редактор персонажей, который проще оригинального, а также популярные моды из мастерской, если в вашей копии игры есть библиотека Steam для вашей системы.
- Достижения Steam, в одиночной игре и на серверах, если есть библиотека Steam для вашей системы. Одно получено на настоящем аккаунте, остальные проверены только тестами. Их можно выключить в настройках.

**Чего ещё нет**

- В редакторе персонажей — создания персонажа с нуля и настройки анимаций мышью. Публикации в мастерскую.
- Части модов: Soundproof Walls 2.0 не запускается, Enhanced Immersion работает не полностью.
- Сборки для macOS, FreeBSD и ARM64 собираются, но их ещё никто не пробовал.

Моды с кодом выключены, пока вы не включите их в лаунчере. Мод на C# может делать на вашем компьютере всё, что можете вы, поэтому включайте только те, чьим авторам доверяете.

Подробное состояние — в [`HANDOFF.md`](../../HANDOFF.md), архитектура — в [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Сборка и запуск

**Нужно:** стабильный [Rust](https://rustup.rs) 1.100.1+, видеокарта с поддержкой Vulkan, Linux или Windows и ваша собственная установка Barotrauma.

На Linux для сборки нужны компилятор C и заголовки ALSA и zlib (Debian и Ubuntu: `sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`), на Windows — инструменты C++ из Visual Studio.

```bash
cargo build --release
```

```bash
# Лаунчер (находит игру в библиотеке Steam, или задайте ABYSSAL_GAME_DIR)
./target/release/abyssal

# Сама игра без лаунчера
./target/release/abyssal play

# Открыть подлодку в тестовом режиме с работающим реактором
./target/release/abyssal play --sub Humpback --reactor-on

# Проверить установку и все пакеты контента
./target/release/abyssal check-install

# Сервер без окна
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

Чтобы указать папку с игрой, используйте `--game-dir <DIR>` или переменную окружения `ABYSSAL_GAME_DIR`.

В версии игры для Windows нет библиотеки Steam для Linux. Чтобы пользоваться с ней Steam на Linux, положите `libsteam_api64.so` из версии игры для Linux в `~/.local/share/abyssal/steam`.

Модам на C# нужны ещё среда .NET 8 и сборки Abyssal для них. Эта команда собирает их, для неё нужен .NET 8 SDK:

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 Участие

Помощь приветствуется. Прочитайте [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (требования, порядок работы, проверки, как сообщать об ошибках) и [`AGENTS.md`](../../AGENTS.md) (правила, включая юридические правила работы с оригиналом). В отчёте об ошибке обязательно указывайте, как её воспроизвести.

## ⚖️ Отказ от ответственности

Abyssal — неофициальный фанатский проект. Он не создан, не одобрен и не поддерживается FakeFish, Undertow Games или Daedalic Entertainment. Barotrauma — товарный знак соответствующих владельцев. Весь контент оригинальной игры принадлежит владельцам и используется только из собственной установки пользователя.

## 📄 Лицензия

Abyssal — свободное программное обеспечение: вы можете распространять и/или изменять его на условиях GNU General Public License, опубликованной Free Software Foundation, версии 3 или (по вашему выбору) любой более поздней версии. См. `COPYING` (текст с https://www.gnu.org/licenses/gpl-3.0.txt). Юридически действует английский текст лицензии.

В качестве дополнительного разрешения Abyssal можно объединять со Steamworks SDK (см. [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Авторы

См. [`AUTHORS.md`](../../AUTHORS.md).
