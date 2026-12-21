<div align="center">

# Abyssal

**Реализация движка Barotrauma на Rust с нуля**

Многопоточность · Рендеринг на GPU через Vulkan · Совместимость с контентом, сохранениями и модами оригинала

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white)](../../COPYING)
![Rust 1.100.1+](https://img.shields.io/badge/rust-1.100.1%2B-orange?logo=rust&logoColor=white)
![Languages: Rust · WGSL · Fluent](https://img.shields.io/badge/languages-Rust%20%C2%B7%20WGSL%20%C2%B7%20Fluent-informational)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/platform-Windows-lightgrey?logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nd2hpdGUnIGQ9J00wIDBoMTEuNHYxMS40SDB6TTEyLjYgMEgyNHYxMS40SDEyLjZ6TTAgMTIuNmgxMS40VjI0SDB6TTEyLjYgMTIuNkgyNFYyNEgxMi42eicvPjwvc3ZnPg==)
![Status](https://img.shields.io/badge/status-early%20development-yellow)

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
> **Abyssal — не самостоятельная игра.** В нём нет кода, графики, звуков, текстов и данных оригинальной игры. Нужна ваша собственная установленная **Barotrauma** (версия 1.15.40.0): весь контент Abyssal берёт из неё.

## ✨ Цели

| | |
|---|---|
| 🎮 **Та же игра** | Ведёт себя и выглядит как оригинал: физика, ИИ, интерфейс и звуки. |
| ⚡ **Быстро** | Многопоточная симуляция и рендеринг на GPU (wgpu / Vulkan). |
| 💾 **Сохранения в обе стороны** | Сохранения оригинала загружаются в Abyssal, и наоборот. |
| 🌐 **Мультиплеер** | Говорит на сетевом протоколе оригинала, поэтому может играть с оригинальными клиентами. |
| 🧩 **Моды** | Пакеты контента на XML, а также моды на C# и Lua. |
| 🌍 **Все языки** | 13 языков, которые поддерживает оригинал. |

## 🚧 Состояние

Abyssal на **ранней стадии разработки**. Сейчас можно открыть подлодку в тестовом режиме и играть в ней:

- физика, вода, кислород и давление, огонь, электросети и механизмы;
- персонажи с анимацией, здоровьем, болезнями и инвентарём;
- оружие, турели, ремонтные инструменты, интерфейсы механизмов, фабрикаторы, сонар;
- экипаж с приказами, чат, ИИ экипажа, проводка и схемные блоки;
- консоль отладки (F3) и загрузочный экран.

Уровни, кампания, мультиплеер и моды с кодом появятся позже. Подробное состояние — в [`HANDOFF.md`](../../HANDOFF.md), архитектура — в [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Сборка и запуск

**Нужно:** стабильный [Rust](https://rustup.rs) 1.100.1+, видеокарта с поддержкой Vulkan, Linux или Windows и ваша собственная установка Barotrauma.

```bash
cargo build --release
```

```bash
# Лаунчер (находит игру в библиотеке Steam, или задайте ABYSSAL_GAME_DIR)
./target/release/abyssal

# Открыть подлодку в тестовом режиме с работающим реактором
./target/release/abyssal play --sub Humpback --reactor-on

# Проверить установку и все пакеты контента
./target/release/abyssal check-install
```

Чтобы указать папку с игрой, используйте `--game-dir <DIR>` или переменную окружения `ABYSSAL_GAME_DIR`.

## 🤝 Участие

Помощь приветствуется. Прочитайте [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (требования, порядок работы, проверки, как сообщать об ошибках) и [`AGENTS.md`](../../AGENTS.md) (правила, включая юридические правила работы с оригиналом). В отчёте об ошибке обязательно указывайте, как её воспроизвести.

## ⚖️ Отказ от ответственности

Abyssal — неофициальный фанатский проект. Он не создан, не одобрен и не поддерживается FakeFish, Undertow Games или Daedalic Entertainment. Barotrauma — товарный знак соответствующих владельцев. Весь контент оригинальной игры принадлежит владельцам и используется только из собственной установки пользователя.

## 📄 Лицензия

Abyssal — свободное программное обеспечение: вы можете распространять и/или изменять его на условиях GNU General Public License, опубликованной Free Software Foundation, версии 3 или (по вашему выбору) любой более поздней версии. См. `COPYING` (текст с https://www.gnu.org/licenses/gpl-3.0.txt). Юридически действует английский текст лицензии.

В качестве дополнительного разрешения Abyssal можно объединять со Steamworks SDK (см. [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Авторы

См. [`AUTHORS.md`](../../AUTHORS.md).
