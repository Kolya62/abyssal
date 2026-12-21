<div align="center">

# Abyssal

**Napisana od zera reimplementacja silnika Barotrauma w Rust**

Wielowątkowość · Renderowanie na GPU przez Vulkan · Zgodność z treścią, zapisami i modami oryginału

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
**Polski** ·
[Português (Brasil)](README.pt-BR.md) ·
[Русский](README.ru.md) ·
[Türkçe](README.tr.md) ·
[简体中文](README.zh-Hans.md) ·
[繁體中文](README.zh-Hant.md)

</div>

---

> [!NOTE]
> To jest tłumaczenie. Wiążąca jest [wersja angielska README](../../README.md).

> [!IMPORTANT]
> **Abyssal nie jest samodzielną grą.** Nie zawiera kodu, grafiki, dźwięków, tekstów ani danych oryginalnej gry. Potrzebujesz własnej zainstalowanej kopii **Barotrauma** (wersja 1.15.40.0); Abyssal wczytuje z niej całą zawartość.

## ✨ Cele

| | |
|---|---|
| 🎮 **Ta sama gra** | Działa i wygląda jak oryginał: fizyka, SI, interfejs i dźwięki. |
| ⚡ **Szybko** | Wielowątkowa symulacja i renderowanie na GPU (wgpu / Vulkan). |
| 💾 **Zapisy w obie strony** | Zapisy oryginału wczytują się w Abyssal i na odwrót. |
| 🌐 **Gra wieloosobowa** | Używa protokołu sieciowego oryginału, więc może grać z oryginalnymi klientami. |
| 🧩 **Mody** | Pakiety treści XML oraz mody z kodem w C# i Lua. |
| 🌍 **Wszystkie języki** | 13 języków obsługiwanych przez oryginał. |

## 🚧 Stan

Abyssal jest na **wczesnym etapie rozwoju**. Obecnie można otworzyć okręt w trybie testowym i w nim grać:

- fizyka, woda, tlen i ciśnienie, ogień, sieci energetyczne i maszyny;
- postacie z animacją, zdrowiem, dolegliwościami i ekwipunkiem;
- broń, wieżyczki, narzędzia naprawcze, interfejsy maszyn, fabrykatory, sonar;
- załoga z rozkazami, czat, SI załogi, okablowanie i skrzynki obwodów;
- konsola debugowania (F3) i ekran ładowania.

Poziomy, kampania, gra wieloosobowa i mody z kodem pojawią się później. Szczegółowy stan opisuje [`HANDOFF.md`](../../HANDOFF.md), a architekturę [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Kompilacja i uruchomienie

**Potrzebujesz:** stabilnego [Rust](https://rustup.rs) 1.100.1+, karty graficznej z obsługą Vulkan, Linuksa lub Windowsa i własnej instalacji Barotrauma.

```bash
cargo build --release
```

```bash
# Launcher (znajduje grę w bibliotece Steam albo ustaw ABYSSAL_GAME_DIR)
./target/release/abyssal

# Otwórz okręt w trybie testowym z działającym reaktorem
./target/release/abyssal play --sub Humpback --reactor-on

# Sprawdź instalację i wszystkie pakiety treści
./target/release/abyssal check-install
```

Użyj `--game-dir <DIR>` lub zmiennej środowiskowej `ABYSSAL_GAME_DIR`, aby wskazać folder gry.

## 🤝 Współpraca

Pomoc jest mile widziana. Przeczytaj [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (wymagania, sposób pracy, kontrole, zgłaszanie błędów) i [`AGENTS.md`](../../AGENTS.md) (zasady, w tym zasady prawne pracy z oryginałem). Zgłoszenie błędu musi zawierać kroki do jego odtworzenia.

## ⚖️ Zastrzeżenie

Abyssal to nieoficjalny projekt fanowski. Nie jest tworzony, zatwierdzany ani wspierany przez FakeFish, Undertow Games ani Daedalic Entertainment. Barotrauma jest znakiem towarowym swoich właścicieli. Cała zawartość oryginalnej gry należy do właścicieli i jest używana wyłącznie z własnej instalacji użytkownika.

## 📄 Licencja

Abyssal jest wolnym oprogramowaniem: możesz je rozpowszechniać i/lub modyfikować na warunkach licencji GNU General Public License opublikowanej przez Free Software Foundation, w wersji 3 lub (według twojego wyboru) dowolnej późniejszej. Zobacz `COPYING` (tekst z https://www.gnu.org/licenses/gpl-3.0.txt). Prawnie wiążący jest angielski tekst licencji.

Jako dodatkowe pozwolenie Abyssal może być łączony z Steamworks SDK (zobacz [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Autorzy

Zobacz [`AUTHORS.md`](../../AUTHORS.md).
