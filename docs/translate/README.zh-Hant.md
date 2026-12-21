<div align="center">

# Abyssal

**以 Rust 從零重寫的 Barotrauma 引擎實作**

多執行緒 · 以 Vulkan 進行 GPU 繪製 · 相容原版的內容、存檔與模組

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
[Русский](README.ru.md) ·
[Türkçe](README.tr.md) ·
[简体中文](README.zh-Hans.md) ·
**繁體中文**

</div>

---

> [!NOTE]
> 這是譯文。以[英文 README](../../README.md)為準。

> [!IMPORTANT]
> **Abyssal 本身並不是一款遊戲。** 它不包含原版遊戲的任何程式碼、美術、音效、文字或資料。你需要自己安裝的 **Barotrauma**(版本 1.15.40.0),Abyssal 會從中載入全部內容。

## ✨ 目標

| | |
|---|---|
| 🎮 **同一款遊戲** | 行為與外觀都和原版一致:物理、AI、介面與音效。 |
| ⚡ **快速** | 多執行緒模擬與 GPU 繪製(wgpu / Vulkan)。 |
| 💾 **存檔雙向相容** | 原版的存檔可以在 Abyssal 中載入,反之亦然。 |
| 🌐 **多人遊戲** | 使用原版的網路協定,因此能與原版用戶端一起遊玩。 |
| 🧩 **模組** | XML 內容套件,以及 C# 與 Lua 程式碼模組。 |
| 🌍 **所有語言** | 原版支援的 13 種語言。 |

## 🚧 狀態

Abyssal 正處於**早期開發**階段。目前你可以在測試模式中開啟一艘潛艇並在其中遊玩:

- 物理、水、氧氣與壓力、火災、電網與機器;
- 具有動畫、生命值、異常狀態與物品欄的角色;
- 武器、砲塔、維修工具、機器介面、製造機、聲納;
- 可下達命令的船員、聊天、船員 AI、接線與電路盒;
- 除錯主控台(F3)與載入畫面。

關卡、戰役、多人遊戲與程式碼模組將於之後加入。詳細狀態請見 [`HANDOFF.md`](../../HANDOFF.md),設計請見 [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md)。

## 🛠️ 建置與執行

**你需要:** 穩定版 [Rust](https://rustup.rs) 1.100.1+ 工具鏈、支援 Vulkan 的顯示卡、Linux 或 Windows,以及你自己安裝的 Barotrauma。

```bash
cargo build --release
```

```bash
# 啟動器(會在你的 Steam 收藏庫中尋找遊戲,或設定 ABYSSAL_GAME_DIR)
./target/release/abyssal

# 在測試模式中開啟潛艇,並讓反應爐運轉
./target/release/abyssal play --sub Humpback --reactor-on

# 檢查你的安裝與所有內容套件
./target/release/abyssal check-install
```

使用 `--game-dir <DIR>` 或環境變數 `ABYSSAL_GAME_DIR` 指定遊戲資料夾。

## 🤝 參與貢獻

歡迎貢獻。請閱讀 [`CONTRIBUTING.md`](../../CONTRIBUTING.md)(參與條件、工作方式、檢查、如何回報錯誤)與 [`AGENTS.md`](../../AGENTS.md)(規則,包括使用原版時的法律規則)。錯誤回報必須附上重現步驟。

## ⚖️ 免責聲明

Abyssal 是非官方的粉絲專案,並非由 FakeFish、Undertow Games 或 Daedalic Entertainment 製作、認可或支援。Barotrauma 是其各自所有者的商標。原版遊戲的所有內容歸其所有者所有,僅從使用者自己的安裝中使用。

## 📄 授權條款

Abyssal 是自由軟體:你可以依據自由軟體基金會發布的 GNU 通用公共授權條款第 3 版或(由你選擇)任何更新版本的條款重新散布和/或修改它。請見 `COPYING`(文字取自 https://www.gnu.org/licenses/gpl-3.0.txt)。具有法律效力的是授權條款的英文本。

作為額外許可,Abyssal 可以與 Steamworks SDK 結合使用(請見 [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md))。

## 👥 作者

請見 [`AUTHORS.md`](../../AUTHORS.md)。
