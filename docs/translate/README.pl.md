<div align="center">

# Abyssal

**Napisana od zera reimplementacja silnika Barotrauma w Rust**

Wielowątkowość · Renderowanie na GPU przez Vulkan · Zgodność z treścią, zapisami i modami oryginału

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
> **Abyssal nie jest samodzielną grą.** Nie zawiera kodu, grafiki, dźwięków, tekstów ani danych oryginalnej gry. Potrzebujesz własnej zainstalowanej kopii **Barotrauma** (wersja 1.15.41.0 lub 1.15.40.0); Abyssal wczytuje z niej całą zawartość.

## ✨ Cele

| | |
|---|---|
| 🎮 **Ta sama gra** | Działa i wygląda jak oryginał: fizyka, SI, interfejs i dźwięki. |
| ⚡ **Szybko** | Wielowątkowa symulacja i renderowanie na GPU (wgpu / Vulkan). |
| 💾 **Zapisy w obie strony** | Zapisy oryginału wczytują się w Abyssal i na odwrót. |
| 🌐 **Gra wieloosobowa** | Używa protokołu sieciowego oryginału, więc może grać z oryginalnymi klientami. |
| 🧩 **Mody** | Pakiety treści, mody Lua i C# dla LuaCs oraz własne mody Abyssal w Rust. |
| 🌍 **Wszystkie języki** | 13 języków obsługiwanych przez oryginał. |

## 🚧 Stan

Abyssal jest **w trakcie tworzenia** a pakiety dla systemów Linux, Windows, macOS i FreeBSD są na [stronie wydań](https://github.com/Kolya62/abyssal/releases). Większość gry już działa, ale wiele rzeczy sprawdzono tylko testami i krótkimi uruchomieniami, a nie długą grą.

**Co działa**

- Kampania dla jednego gracza od początku do końca: poziomy, misje, placówki, SI załogi i wrogów, talenty oraz zapisy w obie strony.
- DLC Home & Harbor, jeśli masz je w swojej instalacji. Nikt jeszcze nie przeszedł go w całości.
- Gra wieloosobowa z oryginalnymi klientami i serwerami tej samej wersji gry: piaskownica, misje i kampania. Serwer można założyć z gry, uruchomić w launcherze albo włączyć bez okna.
- Mody: pakiety treści, mody Lua i C# dla LuaCs oraz własne mody Abyssal w Rust. Wśród wypróbowanych są Real Sonar i Neurotrauma.
- Edytor okrętów i prostszy niż w oryginale edytor postaci oraz popularne mody z Warsztatu, jeśli twoja kopia gry ma bibliotekę Steam dla twojego systemu.
- Osiągnięcia Steam, w grze jednoosobowej i na serwerach, jeśli jest biblioteka Steam dla twojego systemu. Jedno zdobyto na prawdziwym koncie, pozostałe sprawdzono tylko testami. Można je wyłączyć w ustawieniach.

**Czego brakuje**

- W edytorze postaci: tworzenia od zera i ustawiania animacji myszą. Publikowania w Warsztacie.
- Części modów: Soundproof Walls 2.0 nie działa, a Enhanced Immersion działa tylko częściowo.
- Pakiety dla macOS, FreeBSD i ARM64 są budowane, ale nikt ich jeszcze nie wypróbował.

Mody z kodem są wyłączone, dopóki nie włączysz ich w launcherze. Mod w C# może zrobić na twoim komputerze wszystko to, co ty, więc włączaj tylko te, których autorom ufasz.

Szczegółowy stan opisuje [`HANDOFF.md`](../../HANDOFF.md), a architekturę [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Kompilacja i uruchomienie

**Potrzebujesz:** stabilnego [Rust](https://rustup.rs) 1.100.1+, karty graficznej z obsługą Vulkan, Linuksa lub Windowsa i własnej instalacji Barotrauma.

W Linuksie do kompilacji potrzebne są kompilator C oraz nagłówki ALSA i zlib (Debian i Ubuntu: `sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`), a w Windowsie narzędzia C++ z Visual Studio.

```bash
cargo build --release
```

```bash
# Launcher (znajduje grę w bibliotece Steam albo ustaw ABYSSAL_GAME_DIR)
./target/release/abyssal

# Gra bez launchera
./target/release/abyssal play

# Otwórz okręt w trybie testowym z działającym reaktorem
./target/release/abyssal play --sub Humpback --reactor-on

# Sprawdź instalację i wszystkie pakiety treści
./target/release/abyssal check-install

# Serwer bez okna
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

Użyj `--game-dir <DIR>` lub zmiennej środowiskowej `ABYSSAL_GAME_DIR`, aby wskazać folder gry.

Wersja gry dla Windows nie zawiera biblioteki Steam dla Linuksa. Aby używać z nią Steam na Linuksie, umieść `libsteam_api64.so` z linuksowej wersji gry w `~/.local/share/abyssal/steam`.

Mody w C# potrzebują też środowiska .NET 8 i zestawów Abyssal dla nich. To polecenie je buduje i wymaga .NET 8 SDK:

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 Współpraca

Pomoc jest mile widziana. Przeczytaj [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (wymagania, sposób pracy, kontrole, zgłaszanie błędów) i [`AGENTS.md`](../../AGENTS.md) (zasady, w tym zasady prawne pracy z oryginałem). Zgłoszenie błędu musi zawierać kroki do jego odtworzenia.

## ⚖️ Zastrzeżenie

Abyssal to nieoficjalny projekt fanowski. Nie jest tworzony, zatwierdzany ani wspierany przez FakeFish, Undertow Games ani Daedalic Entertainment. Barotrauma jest znakiem towarowym swoich właścicieli. Cała zawartość oryginalnej gry należy do właścicieli i jest używana wyłącznie z własnej instalacji użytkownika.

## 📄 Licencja

Abyssal jest wolnym oprogramowaniem: możesz je rozpowszechniać i/lub modyfikować na warunkach licencji GNU General Public License opublikowanej przez Free Software Foundation, w wersji 3 lub (według twojego wyboru) dowolnej późniejszej. Zobacz `COPYING` (tekst z https://www.gnu.org/licenses/gpl-3.0.txt). Prawnie wiążący jest angielski tekst licencji.

Jako dodatkowe pozwolenie Abyssal może być łączony z Steamworks SDK (zobacz [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Autorzy

Zobacz [`AUTHORS.md`](../../AUTHORS.md).
