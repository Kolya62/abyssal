<div align="center">

# Abyssal

**Rust로 처음부터 새로 작성한 Barotrauma 엔진 재구현**

멀티스레드 · Vulkan GPU 렌더링 · 원작의 콘텐츠, 저장 파일, 모드와 호환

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
**한국어** ·
[Polski](README.pl.md) ·
[Português (Brasil)](README.pt-BR.md) ·
[Русский](README.ru.md) ·
[Türkçe](README.tr.md) ·
[简体中文](README.zh-Hans.md) ·
[繁體中文](README.zh-Hant.md)

</div>

---

> [!NOTE]
> 이 문서는 번역본입니다. 기준 문서는 [영어 README](../../README.md)입니다.

> [!IMPORTANT]
> **Abyssal은 그 자체로는 게임이 아닙니다.** 원작 게임의 코드, 그래픽, 사운드, 텍스트, 데이터를 전혀 포함하지 않습니다. 직접 설치한 **Barotrauma**(버전 1.15.41.0 또는 1.15.40.0)가 필요하며, Abyssal은 모든 콘텐츠를 여기에서 불러옵니다.

## ✨ 목표

| | |
|---|---|
| 🎮 **같은 게임** | 물리, AI, UI, 사운드까지 원작과 똑같이 동작하고 보입니다. |
| ⚡ **빠름** | 멀티스레드 시뮬레이션과 GPU 렌더링(wgpu / Vulkan). |
| 💾 **양방향 저장 파일** | 원작의 저장 파일을 Abyssal에서 불러올 수 있고, 그 반대도 가능합니다. |
| 🌐 **멀티플레이** | 원작의 네트워크 프로토콜을 사용하므로 원작 클라이언트와 함께 플레이할 수 있습니다. |
| 🧩 **모드** | 콘텐츠 패키지, LuaCs용 Lua 및 C# 모드, Abyssal 자체 Rust 모드. |
| 🌍 **모든 언어** | 원작이 지원하는 13개 언어. |

## 🚧 현재 상태

Abyssal은 **개발 중**이며, Linux, Windows, macOS, FreeBSD용 패키지는 [릴리스 페이지](https://github.com/Kolya62/abyssal/releases)에 있습니다. 게임의 대부분은 이미 작동하지만, 상당 부분은 테스트와 짧은 실행으로만 확인했고 오래 플레이해 보지는 않았습니다.

**작동하는 것**

- 처음부터 끝까지의 싱글플레이 캠페인: 레벨, 임무, 전초기지, 승무원과 적의 AI, 재능, 양방향 저장 파일.
- 설치에 포함되어 있다면 Home & Harbor DLC. 아직 끝까지 플레이한 사람은 없습니다.
- 같은 게임 버전의 원작 클라이언트 및 서버와의 멀티플레이: 샌드박스, 임무, 캠페인. 게임 안에서 호스트하거나, 런처에서 서버를 시작하거나, 창 없이 실행할 수 있습니다.
- 모드: 콘텐츠 패키지, LuaCs용 Lua 및 C# 모드, Abyssal 자체 Rust 모드. Real Sonar와 Neurotrauma 등을 시험해 보았습니다.
- 잠수함 편집기와 원작보다 단순한 캐릭터 편집기. 게임에 사용 중인 시스템용 Steam 라이브러리가 있으면 창작마당의 인기 모드 목록도 볼 수 있습니다.
- 사용 중인 시스템용 Steam 라이브러리가 있으면 싱글플레이와 서버에서의 Steam 도전 과제. 실제 계정으로 하나를 획득해 보았고, 나머지는 테스트로만 확인했습니다. 설정에서 끌 수 있습니다.

**아직 없는 것**

- 캐릭터 편집기에서 처음부터 새로 만들기와 마우스로 애니메이션 조정하기. 창작마당에 올리기.
- 일부 모드: Soundproof Walls 2.0은 작동하지 않고, Enhanced Immersion은 일부만 작동합니다.
- macOS, FreeBSD, ARM64용 패키지는 빌드되지만 아직 아무도 시험해 보지 않았습니다.

코드가 들어 있는 모드는 런처에서 켜기 전까지 꺼져 있습니다. C# 모드는 컴퓨터에서 사용자가 할 수 있는 모든 일을 할 수 있으므로, 제작자를 신뢰하는 모드만 켜세요.

자세한 현황은 [`HANDOFF.md`](../../HANDOFF.md), 설계는 [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md)에 있습니다.

## 🛠️ 빌드와 실행

**필요한 것:** 안정 버전 [Rust](https://rustup.rs) 1.100.1+ 툴체인, Vulkan을 지원하는 GPU, Linux 또는 Windows, 그리고 직접 설치한 Barotrauma.

Linux에서 빌드하려면 C 컴파일러와 ALSA, zlib 헤더가 필요합니다(Debian과 Ubuntu: `sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`). Windows에서는 Visual Studio의 C++ 도구가 필요합니다.

```bash
cargo build --release
```

```bash
# 런처(Steam 라이브러리에서 게임을 찾습니다. 또는 ABYSSAL_GAME_DIR를 설정하세요)
./target/release/abyssal

# 런처 없이 게임 실행
./target/release/abyssal play

# 원자로가 가동된 상태로 잠수함을 테스트 모드로 열기
./target/release/abyssal play --sub Humpback --reactor-on

# 설치와 모든 콘텐츠 패키지 검사
./target/release/abyssal check-install

# 창 없는 서버
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

게임 폴더는 `--game-dir <DIR>` 또는 환경 변수 `ABYSSAL_GAME_DIR`로 지정할 수 있습니다.

Windows 버전 게임에는 Linux용 Steam 라이브러리가 없습니다. Linux에서 이 버전으로 Steam을 사용하려면 Linux 버전 게임의 `libsteam_api64.so`를 `~/.local/share/abyssal/steam`에 넣으세요.

C# 모드에는 .NET 8 런타임과 Abyssal의 전용 어셈블리도 필요합니다. 다음 명령으로 어셈블리를 빌드하며, .NET 8 SDK가 필요합니다.

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 기여하기

기여를 환영합니다. [`CONTRIBUTING.md`](../../CONTRIBUTING.md)(참여 요건, 작업 방식, 검사, 버그 신고 방법)와 [`AGENTS.md`](../../AGENTS.md)(원작을 다룰 때의 법적 규칙을 포함한 규칙)를 읽어 주세요. 버그 신고에는 재현 방법이 반드시 포함되어야 합니다.

## ⚖️ 면책 조항

Abyssal은 비공식 팬 프로젝트입니다. FakeFish, Undertow Games, Daedalic Entertainment가 제작, 승인, 지원하지 않습니다. Barotrauma는 해당 소유자의 상표입니다. 원작 게임의 모든 콘텐츠는 소유자에게 있으며, 사용자 본인의 설치본에서만 사용됩니다.

## 📄 라이선스

Abyssal은 자유 소프트웨어입니다. Free Software Foundation이 발행한 GNU General Public License 버전 3 또는 (선택에 따라) 그 이후 버전의 조건에 따라 재배포하거나 수정할 수 있습니다. `COPYING`(https://www.gnu.org/licenses/gpl-3.0.txt의 본문)을 참고하세요. 법적으로는 영어 라이선스 본문이 적용됩니다.

추가 허가로서 Abyssal은 Steamworks SDK와 결합할 수 있습니다([`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md) 참고).

## 👥 저자

[`AUTHORS.md`](../../AUTHORS.md)를 참고하세요.
