<div align="center">

# Abyssal

**用 Rust 从零重写的 Barotrauma 引擎实现**

多线程 · 基于 Vulkan 的 GPU 渲染 · 兼容原版的内容、存档和模组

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
**简体中文** ·
[繁體中文](README.zh-Hant.md)

</div>

---

> [!NOTE]
> 这是译文。以[英文 README](../../README.md)为准。

> [!IMPORTANT]
> **Abyssal 本身并不是一款游戏。** 它不包含原版游戏的任何代码、美术、声音、文本或数据。你需要自己安装的 **Barotrauma**(版本 1.15.40.0),Abyssal 从中加载全部内容。

## ✨ 目标

| | |
|---|---|
| 🎮 **同一款游戏** | 行为和外观与原版一致:物理、AI、界面和声音。 |
| ⚡ **快速** | 多线程模拟和 GPU 渲染(wgpu / Vulkan)。 |
| 💾 **存档双向兼容** | 原版的存档可以在 Abyssal 中加载,反之亦然。 |
| 🌐 **多人游戏** | 使用原版的网络协议,因此可以与原版客户端一起游戏。 |
| 🧩 **模组** | XML 内容包,以及 C# 和 Lua 代码模组。 |
| 🌍 **所有语言** | 原版支持的 13 种语言。 |

## 🚧 状态

Abyssal 处于**早期开发**阶段。目前你可以在测试模式中打开一艘潜艇并在其中游玩:

- 物理、水、氧气和压力、火灾、电网和机器;
- 带有动画、生命值、异常状态和物品栏的角色;
- 武器、炮塔、维修工具、机器界面、制造机、声呐;
- 可下达命令的船员、聊天、船员 AI、接线和电路盒;
- 调试控制台(F3)和加载画面。

关卡、战役、多人游戏和代码模组将在之后加入。详细状态见 [`HANDOFF.md`](../../HANDOFF.md),设计见 [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md)。

## 🛠️ 构建与运行

**你需要:** 稳定版 [Rust](https://rustup.rs) 1.100.1+ 工具链、支持 Vulkan 的显卡、Linux 或 Windows,以及你自己安装的 Barotrauma。

```bash
cargo build --release
```

```bash
# 启动器(会在你的 Steam 库中查找游戏,或设置 ABYSSAL_GAME_DIR)
./target/release/abyssal

# 在测试模式中打开潜艇,并让反应堆运行
./target/release/abyssal play --sub Humpback --reactor-on

# 检查你的安装和所有内容包
./target/release/abyssal check-install
```

使用 `--game-dir <DIR>` 或环境变量 `ABYSSAL_GAME_DIR` 指定游戏文件夹。

## 🤝 参与贡献

欢迎贡献。请阅读 [`CONTRIBUTING.md`](../../CONTRIBUTING.md)(参与要求、工作方式、检查、如何报告错误)和 [`AGENTS.md`](../../AGENTS.md)(规则,包括使用原版时的法律规则)。错误报告必须包含复现步骤。

## ⚖️ 免责声明

Abyssal 是非官方的粉丝项目,并非由 FakeFish、Undertow Games 或 Daedalic Entertainment 制作、认可或支持。Barotrauma 是其各自所有者的商标。原版游戏的所有内容归其所有者所有,仅从用户自己的安装中使用。

## 📄 许可证

Abyssal 是自由软件:你可以依据自由软件基金会发布的 GNU 通用公共许可证第 3 版或(由你选择)任何更高版本的条款重新分发和/或修改它。参见 `COPYING`(文本来自 https://www.gnu.org/licenses/gpl-3.0.txt)。具有法律效力的是许可证的英文文本。

作为额外许可,Abyssal 可以与 Steamworks SDK 结合使用(参见 [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md))。

## 👥 作者

参见 [`AUTHORS.md`](../../AUTHORS.md)。
