<div align="center">

# Abyssal

**以 Rust 從零重寫的 Barotrauma 引擎實作**

多執行緒 · 以 Vulkan 進行 GPU 繪製 · 相容原版的內容、存檔與模組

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
[Русский](README.ru.md) ·
[Türkçe](README.tr.md) ·
[简体中文](README.zh-Hans.md) ·
**繁體中文**

</div>

---

> [!NOTE]
> 這是譯文。以[英文 README](../../README.md)為準。

> [!IMPORTANT]
> **Abyssal 本身並不是一款遊戲。** 它不包含原版遊戲的任何程式碼、美術、音效、文字或資料。你需要自己安裝的 **Barotrauma**(版本 1.15.41.0 或 1.15.40.0),Abyssal 會從中載入全部內容。

## ✨ 目標

| | |
|---|---|
| 🎮 **同一款遊戲** | 行為與外觀都和原版一致:物理、AI、介面與音效。 |
| ⚡ **快速** | 多執行緒模擬與 GPU 繪製(wgpu / Vulkan)。 |
| 💾 **存檔雙向相容** | 原版的存檔可以在 Abyssal 中載入,反之亦然。 |
| 🌐 **多人遊戲** | 使用原版的網路協定,因此能與原版用戶端一起遊玩。 |
| 🧩 **模組** | 內容套件、為 LuaCs 製作的 Lua 與 C# 模組,以及 Abyssal 自己的 Rust 模組。 |
| 🌍 **所有語言** | 原版支援的 13 種語言。 |

## 🚧 狀態

Abyssal **正在開發中**,Linux、Windows、macOS 與 FreeBSD 的安裝包在[發布頁面](https://github.com/Kolya62/abyssal/releases)。遊戲的大部分內容已經可用,但許多部分只經過測試與短時間執行的檢查,尚未經過長時間遊玩。

**已經可用**

- 從頭到尾的單人戰役:關卡、任務、前哨站、船員與敵人的 AI、天賦,以及雙向存檔。
- Home & Harbor DLC(如果你的安裝中包含它)。目前還沒有人完整通關過。
- 與相同遊戲版本的原版用戶端與伺服器連線:沙盒、任務與戰役。可以在遊戲內開設房間,在啟動器中啟動伺服器,也可以無視窗執行。
- 模組:內容套件、為 LuaCs 製作的 Lua 與 C# 模組,以及 Abyssal 自己的 Rust 模組。已試過的包括 Real Sonar 與 Neurotrauma。
- 潛艇編輯器,以及比原版簡單的角色編輯器;如果你的遊戲帶有適用於本系統的 Steam 函式庫,還可以瀏覽工作坊的熱門模組。
- Steam 成就,單人遊戲與伺服器上均可獲得,前提是有適用於本系統的 Steam 函式庫。其中一個已用真實帳戶獲得,其餘僅經過測試。可以在設定中關閉。

**尚未完成**

- 角色編輯器中從零建立角色與用滑鼠調整動畫。發布到工作坊。
- 部分模組:Soundproof Walls 2.0 無法執行,Enhanced Immersion 只能部分執行。
- macOS、FreeBSD 與 ARM64 的安裝包可以建置,但還沒有人試用過。

含程式碼的模組預設關閉,需要你在啟動器中開啟。C# 模組可以在你的電腦上做你能做的一切,所以請只開啟你信任其作者的模組。

詳細狀態請見 [`HANDOFF.md`](../../HANDOFF.md),設計請見 [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md)。

## 🛠️ 建置與執行

**你需要:** 穩定版 [Rust](https://rustup.rs) 1.100.1+ 工具鏈、支援 Vulkan 的顯示卡、Linux 或 Windows,以及你自己安裝的 Barotrauma。

在 Linux 上建置需要 C 編譯器以及 ALSA 與 zlib 的標頭檔(Debian 與 Ubuntu:`sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`),在 Windows 上需要 Visual Studio 的 C++ 工具。

```bash
cargo build --release
```

```bash
# 啟動器(會在你的 Steam 收藏庫中尋找遊戲,或設定 ABYSSAL_GAME_DIR)
./target/release/abyssal

# 不透過啟動器直接執行遊戲
./target/release/abyssal play

# 在測試模式中開啟潛艇,並讓反應爐運轉
./target/release/abyssal play --sub Humpback --reactor-on

# 檢查你的安裝與所有內容套件
./target/release/abyssal check-install

# 無視窗伺服器
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

使用 `--game-dir <DIR>` 或環境變數 `ABYSSAL_GAME_DIR` 指定遊戲資料夾。

Windows 版遊戲不附 Linux 用的 Steam 函式庫。要在 Linux 上搭配它使用 Steam,請把 Linux 版遊戲中的 `libsteam_api64.so` 放到 `~/.local/share/abyssal/steam`。

C# 模組還需要 .NET 8 執行階段與 Abyssal 為它們準備的組件。下面的指令用於建置這些組件,需要 .NET 8 SDK:

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 參與貢獻

歡迎貢獻。請閱讀 [`CONTRIBUTING.md`](../../CONTRIBUTING.md)(參與條件、工作方式、檢查、如何回報錯誤)與 [`AGENTS.md`](../../AGENTS.md)(規則,包括使用原版時的法律規則)。錯誤回報必須附上重現步驟。

## ⚖️ 免責聲明

Abyssal 是非官方的粉絲專案,並非由 FakeFish、Undertow Games 或 Daedalic Entertainment 製作、認可或支援。Barotrauma 是其各自所有者的商標。原版遊戲的所有內容歸其所有者所有,僅從使用者自己的安裝中使用。

## 📄 授權條款

Abyssal 是自由軟體:你可以依據自由軟體基金會發布的 GNU 通用公共授權條款第 3 版或(由你選擇)任何更新版本的條款重新散布和/或修改它。請見 `COPYING`(文字取自 https://www.gnu.org/licenses/gpl-3.0.txt)。具有法律效力的是授權條款的英文本。

作為額外許可,Abyssal 可以與 Steamworks SDK 結合使用(請見 [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md))。

## 👥 作者

請見 [`AUTHORS.md`](../../AUTHORS.md)。
