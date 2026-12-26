<div align="center">

# Abyssal

**用 Rust 从零重写的 Barotrauma 引擎实现**

多线程 · 基于 Vulkan 的 GPU 渲染 · 兼容原版的内容、存档和模组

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
**简体中文** ·
[繁體中文](README.zh-Hant.md)

</div>

---

> [!NOTE]
> 这是译文。以[英文 README](../../README.md)为准。

> [!IMPORTANT]
> **Abyssal 本身并不是一款游戏。** 它不包含原版游戏的任何代码、美术、声音、文本或数据。你需要自己安装的 **Barotrauma**(版本 1.15.41.0 或 1.15.40.0),Abyssal 从中加载全部内容。

## ✨ 目标

| | |
|---|---|
| 🎮 **同一款游戏** | 行为和外观与原版一致:物理、AI、界面和声音。 |
| ⚡ **快速** | 多线程模拟和 GPU 渲染(wgpu / Vulkan)。 |
| 💾 **存档双向兼容** | 原版的存档可以在 Abyssal 中加载,反之亦然。 |
| 🌐 **多人游戏** | 使用原版的网络协议,因此可以与原版客户端一起游戏。 |
| 🧩 **模组** | 内容包、为 LuaCs 制作的 Lua 和 C# 模组,以及 Abyssal 自己的 Rust 模组。 |
| 🌍 **所有语言** | 原版支持的 13 种语言。 |

## 🚧 状态

Abyssal **正在开发中**,Linux、Windows、macOS 和 FreeBSD 的安装包在[发布页面](https://github.com/Kolya62/abyssal/releases)。游戏的大部分内容已经可用,但许多部分只经过测试和短时间运行的检查,还没有经过长时间游玩。

**已经可用**

- 从头到尾的单人战役:关卡、任务、前哨站、船员和敌人的 AI、天赋,以及双向存档。
- Home & Harbor DLC(如果你的安装中包含它)。目前还没有人完整通关过。
- 与相同游戏版本的原版客户端和服务器联机:沙盒、任务和战役。可以在游戏内开设房间,在启动器中启动服务器,也可以无窗口运行。
- 模组:内容包、为 LuaCs 制作的 Lua 和 C# 模组,以及 Abyssal 自己的 Rust 模组。已试过的包括 Real Sonar 和 Neurotrauma。
- 潜艇编辑器,以及比原版简单的角色编辑器;如果你的游戏带有适用于本系统的 Steam 库,还可以浏览创意工坊的热门模组。
- Steam 成就,单人游戏和服务器上均可获得,前提是有适用于本系统的 Steam 库。其中一个已用真实账户获得,其余仅经过测试。可以在设置中关闭。

**尚未完成**

- 角色编辑器中从零创建角色和用鼠标调整动画。发布到创意工坊。
- 部分模组:Soundproof Walls 2.0 无法运行,Enhanced Immersion 只能部分运行。
- macOS、FreeBSD 和 ARM64 的安装包可以构建,但还没有人试用过。

含代码的模组默认关闭,需要你在启动器中开启。C# 模组可以在你的电脑上做你能做的一切,所以请只开启你信任其作者的模组。

详细状态见 [`HANDOFF.md`](../../HANDOFF.md),设计见 [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md)。

## 🛠️ 构建与运行

**你需要:** 稳定版 [Rust](https://rustup.rs) 1.100.1+ 工具链、支持 Vulkan 的显卡、Linux 或 Windows,以及你自己安装的 Barotrauma。

在 Linux 上构建需要 C 编译器以及 ALSA 和 zlib 的头文件(Debian 和 Ubuntu:`sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`),在 Windows 上需要 Visual Studio 的 C++ 工具。

```bash
cargo build --release
```

```bash
# 启动器(会在你的 Steam 库中查找游戏,或设置 ABYSSAL_GAME_DIR)
./target/release/abyssal

# 不通过启动器直接运行游戏
./target/release/abyssal play

# 在测试模式中打开潜艇,并让反应堆运行
./target/release/abyssal play --sub Humpback --reactor-on

# 检查你的安装和所有内容包
./target/release/abyssal check-install

# 无窗口服务器
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

使用 `--game-dir <DIR>` 或环境变量 `ABYSSAL_GAME_DIR` 指定游戏文件夹。

Windows 版游戏不带 Linux 用的 Steam 库。要在 Linux 上配合它使用 Steam,请把 Linux 版游戏中的 `libsteam_api64.so` 放到 `~/.local/share/abyssal/steam`。

C# 模组还需要 .NET 8 运行时和 Abyssal 为它们准备的程序集。下面的命令用于构建这些程序集,需要 .NET 8 SDK:

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 参与贡献

欢迎贡献。请阅读 [`CONTRIBUTING.md`](../../CONTRIBUTING.md)(参与要求、工作方式、检查、如何报告错误)和 [`AGENTS.md`](../../AGENTS.md)(规则,包括使用原版时的法律规则)。错误报告必须包含复现步骤。

## ⚖️ 免责声明

Abyssal 是非官方的粉丝项目,并非由 FakeFish、Undertow Games 或 Daedalic Entertainment 制作、认可或支持。Barotrauma 是其各自所有者的商标。原版游戏的所有内容归其所有者所有,仅从用户自己的安装中使用。

## 📄 许可证

Abyssal 是自由软件:你可以依据自由软件基金会发布的 GNU 通用公共许可证第 3 版或(由你选择)任何更高版本的条款重新分发和/或修改它。参见 `COPYING`(文本来自 https://www.gnu.org/licenses/gpl-3.0.txt)。具有法律效力的是许可证的英文文本。

作为额外许可,Abyssal 可以与 Steamworks SDK 结合使用(参见 [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md))。

## 👥 作者

参见 [`AUTHORS.md`](../../AUTHORS.md)。
