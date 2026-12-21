<div align="center">

# Abyssal

**Rust로 처음부터 새로 작성한 Barotrauma 엔진 재구현**

멀티스레드 · Vulkan GPU 렌더링 · 원작의 콘텐츠, 저장 파일, 모드와 호환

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
> **Abyssal은 그 자체로는 게임이 아닙니다.** 원작 게임의 코드, 그래픽, 사운드, 텍스트, 데이터를 전혀 포함하지 않습니다. 직접 설치한 **Barotrauma**(버전 1.15.40.0)가 필요하며, Abyssal은 모든 콘텐츠를 여기에서 불러옵니다.

## ✨ 목표

| | |
|---|---|
| 🎮 **같은 게임** | 물리, AI, UI, 사운드까지 원작과 똑같이 동작하고 보입니다. |
| ⚡ **빠름** | 멀티스레드 시뮬레이션과 GPU 렌더링(wgpu / Vulkan). |
| 💾 **양방향 저장 파일** | 원작의 저장 파일을 Abyssal에서 불러올 수 있고, 그 반대도 가능합니다. |
| 🌐 **멀티플레이** | 원작의 네트워크 프로토콜을 사용하므로 원작 클라이언트와 함께 플레이할 수 있습니다. |
| 🧩 **모드** | XML 콘텐츠 패키지와 C#, Lua 코드 모드. |
| 🌍 **모든 언어** | 원작이 지원하는 13개 언어. |

## 🚧 현재 상태

Abyssal은 **초기 개발** 단계입니다. 현재는 잠수함을 테스트 모드로 열어 그 안에서 플레이할 수 있습니다.

- 물리, 물, 산소와 압력, 화재, 전력망과 기계
- 애니메이션, 체력, 상태 이상, 인벤토리를 갖춘 캐릭터
- 무기, 포탑, 수리 도구, 기계 인터페이스, 제작기, 소나
- 명령을 받는 승무원, 채팅, 승무원 AI, 배선과 회로 상자
- 디버그 콘솔(F3)과 로딩 화면

레벨, 캠페인, 멀티플레이, 코드 모드는 나중에 추가됩니다. 자세한 현황은 [`HANDOFF.md`](../../HANDOFF.md), 설계는 [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md)에 있습니다.

## 🛠️ 빌드와 실행

**필요한 것:** 안정 버전 [Rust](https://rustup.rs) 1.100.1+ 툴체인, Vulkan을 지원하는 GPU, Linux 또는 Windows, 그리고 직접 설치한 Barotrauma.

```bash
cargo build --release
```

```bash
# 런처(Steam 라이브러리에서 게임을 찾습니다. 또는 ABYSSAL_GAME_DIR를 설정하세요)
./target/release/abyssal

# 원자로가 가동된 상태로 잠수함을 테스트 모드로 열기
./target/release/abyssal play --sub Humpback --reactor-on

# 설치와 모든 콘텐츠 패키지 검사
./target/release/abyssal check-install
```

게임 폴더는 `--game-dir <DIR>` 또는 환경 변수 `ABYSSAL_GAME_DIR`로 지정할 수 있습니다.

## 🤝 기여하기

기여를 환영합니다. [`CONTRIBUTING.md`](../../CONTRIBUTING.md)(참여 요건, 작업 방식, 검사, 버그 신고 방법)와 [`AGENTS.md`](../../AGENTS.md)(원작을 다룰 때의 법적 규칙을 포함한 규칙)를 읽어 주세요. 버그 신고에는 재현 방법이 반드시 포함되어야 합니다.

## ⚖️ 면책 조항

Abyssal은 비공식 팬 프로젝트입니다. FakeFish, Undertow Games, Daedalic Entertainment가 제작, 승인, 지원하지 않습니다. Barotrauma는 해당 소유자의 상표입니다. 원작 게임의 모든 콘텐츠는 소유자에게 있으며, 사용자 본인의 설치본에서만 사용됩니다.

## 📄 라이선스

Abyssal은 자유 소프트웨어입니다. Free Software Foundation이 발행한 GNU General Public License 버전 3 또는 (선택에 따라) 그 이후 버전의 조건에 따라 재배포하거나 수정할 수 있습니다. `COPYING`(https://www.gnu.org/licenses/gpl-3.0.txt의 본문)을 참고하세요. 법적으로는 영어 라이선스 본문이 적용됩니다.

추가 허가로서 Abyssal은 Steamworks SDK와 결합할 수 있습니다([`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md) 참고).

## 👥 저자

[`AUTHORS.md`](../../AUTHORS.md)를 참고하세요.
