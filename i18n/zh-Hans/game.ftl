# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (zh-Hans).

# review
menu-version = Abyssal { $version }（游戏 { $game }）
# review
menu-disclaimer = Abyssal 是游戏引擎的非官方重新实现，需要您拥有原版游戏。
# review
menu-not-implemented = 尚未实现
# review
settings-remote-content = 从游戏网站加载新闻
# review
settings-remote-content-tooltip = 在主菜单显示新闻栏，并使用游戏网站上的垃圾服务器列表。默认关闭：未经您允许，Abyssal 不会连接任何服务器。
# review
settings-use-steam = 使用 Steam
# review
settings-use-steam-tooltip = 成就、公共服务器、好友以及其他玩家的服务器需要它。Steam 运行时会显示您正在游戏并记录时间。关闭后，Abyssal 完全不会加载 Steam，您可以通过地址加入服务器。
# review
settings-achievements = Steam 成就
# review
settings-achievements-tooltip = Abyssal 会把您的成就以及行驶公里数等数据告诉 Steam。为此，Steam 会随游戏一起启动。关闭后，Steam 不会得到任何信息，只在您打开多人游戏界面时才启动。使用作弊后，在重新启动游戏之前无法获得成就。
# review
steam-off-by-setting = 设置中已关闭 Steam：不显示公共服务器和好友。您可以通过地址加入。
# review
steam-off-no-library = 此游戏副本没有适用于本系统的 Steam 库：不显示公共服务器和好友。您可以通过地址加入。
# review
steam-off-failed = 无法启动 Steam：不显示公共服务器和好友。您可以通过地址加入。
# review
steam-off-logged-off = 您尚未登录 Steam：不显示公共服务器和好友。您可以通过地址加入。
# review
settings-recommended = { $name }（推荐）
# review
settings-texture-compression-tooltip = 纹理占用的显存约为原来的四分之一，肉眼看不出差别。压缩副本在后台生成，因此从下次启动起才会见效。

# review
support-title = 支持作者（USDT）
# review
support-copy = 点击复制地址
# review
support-warning = 请只发送 USDT，并且只使用地址旁边标明的网络。其他币种或网络的转账将会丢失。

# review
mods-folder-readonly = Abyssal 不会修改游戏文件夹。请在原版游戏或文件管理器中进行此操作。
# review
mods-code-not-supported = 此模组包含 C# 代码。Abyssal 目前不运行它：只加载其内容文件。
# review
mods-code-off = 此模组包含未运行的 Lua 脚本。可以在启动器的模组页面中启用。
# review
mods-code-on = 此模组的 Lua 脚本会运行。

# review
view-biome-unknown = 未知的生物群系“{ $biome }”。有效的关卡生成标识符：{ $valid }

# review
circuitbox-filter = 筛选

# review
pause-menu-quit-game = 退出游戏
# review
pause-menu-quit-game-verification = 退出游戏？未保存的进度将会丢失。
# review
round-start-failed =
    无法开始本轮：
    { $error }

    你的存档未被更改。

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
# review
npc-service-map = Abyssal 尚未实现战役地图。

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

# review
gfx-anti-aliasing = 抗锯齿
# review
gfx-anti-aliasing-tooltip = 平滑墙壁、旋转物体和阴影的锯齿边缘。文字和界面保持清晰。原版游戏没有此功能。
# review
gfx-anti-aliasing-off = 关闭
# review
gfx-anti-aliasing-fxaa = FXAA（快速）
# review
gfx-anti-aliasing-smaa = SMAA（更好）
# review
gfx-world-resolution = 世界分辨率
# review
gfx-world-resolution-tooltip = 以大于窗口的尺寸绘制世界再缩小：画面最干净，但显卡负担最多增加到四倍。原版游戏没有此功能。
# review
gfx-world-resolution-window = 与窗口相同
# review
gfx-mipmaps = 多级渐远纹理
# review
gfx-mipmaps-tooltip = 减少镜头拉远时细小部分的闪烁。多占用三分之一的显存。原版游戏没有此功能。

# review
server-start-failed = 无法启动服务器：{ $error }

# review
net-mods-code-note = 模组中的代码（C#、Lua、WebAssembly）不会被安装，也不会运行。
# review
net-mods-code-found = 以下模组包含不会运行的代码，因此你的游戏可能与服务器不同：{ $mods }
# review
net-mods-other-game = 服务器的游戏文件与你的不同。双方需要相同版本的游戏。
# review
net-mods-failed = 无法下载模组“{ $mod }”。{ $reason }
# review
net-mods-error-disk = 无法读取或写入其文件。
# review
net-mods-error-large = 它太大了。
# review
net-mods-error-broken = 服务器发送的文件已损坏或不被允许。
# review
net-mods-error-manifest = 无法加载。
# review
net-mods-error-plugin = 它包含服务器不得发送的插件。
# review
net-mods-error-hash = 服务器发送的模组与它使用的不同。
# review
net-mods-content-failed = 无法使用服务器的模组加载游戏：{ $reason }

# review
server-settings-without-effect = * 在 Abyssal 服务器上尚未生效。

# The Workshop in the Mods tab.
# review
workshop-needs-steam = 热门模组列表来自 Steam。请启动 Steam 并登录后查看。
# review
workshop-nothing-found = 没有符合这些词的模组。
