# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (zh-Hans): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

# review
console-no-tokens = “{ $line }”中没有可执行的内容。
# review
console-unknown-command = 未知命令“{ $name }”。输入 help 查看列表。
# review
console-help-unknown = 没有名为“{ $name }”的命令。
# review
console-cheat-required = “{ $command }”是作弊命令。请先用 enablecheats 开启作弊。
# review
console-cheat-achievements = 开启作弊后，在重启游戏前成就将被禁用。
# review
console-cheats-enabled = 作弊命令已开启。
# review
console-achievements-off = 本次会话剩余时间内成就已禁用。
# review
console-not-permitted = 你没有使用“{ $name }”的权限。
# review
console-sent-to-server = 已发送到服务器：{ $line }
# review
console-warning = 警告：{ $text }
# review
console-inner-exception = 原因：{ $text }
# review
console-no-matching-character = 没有匹配的角色。
# review
console-several-characters = 有多个角色匹配。请添加 0 到 { $max } 的序号来选择。
# review
console-character-index-range = 序号超出范围。请使用 0 到 { $max }。
# review
console-character-you = { $name }（你）
# review
console-no-controlled-character = 你没有在控制角色。
# review
console-give-no-item = 请指定要给予的物品。
# review
console-item-not-found = 没有物品“{ $item }”。
# review
console-item-did-you-mean = 是不是“{ $name }”？
# review
console-item-quote-hint = 含空格的名称请加引号：spawnitem "{ $name }"
# review
console-item-spawn-failed = 生成物品失败（参数：{ $args }）。
# review
console-spawn-bad-team = “{ $value }”不是阵营。
# review
console-spawn-bad-crew-flag = 无法将“{ $value }”读作“加入船员”；使用 { $default }。
# review
console-teleport-not-in-round = 只能在回合中传送。
# review
console-teleport-unknown-location = 未知的传送位置“{ $location }”。
# review
console-teleport-no-character = 没有可传送的对象；请检查参数。
# review
console-godmode-on = { $name } 的上帝模式：开
# review
console-godmode-off = { $name } 的上帝模式：关
# review
console-affliction-no-strength = 请指定病症的强度。
# review
console-affliction-unknown = 未知病症“{ $name }”。
# review
console-affliction-bad-strength = “{ $value }”不是有效的强度。
# review
console-healed = { $name }：已清除伤害和常见病症
# review
console-healed-all = { $name }：已清除所有病症
# review
console-killed = { $name }：已死亡
# review
console-freecam-on = 自由视角：开
# review
console-freecam-off = 自由视角：关
# review
console-freecam-lost-character = 无法返回之前的角色：角色已死亡或不存在。
# review
console-pause-state = { $paused ->
    [true] 游戏已暂停
   *[false] 游戏已继续
}
# review
console-pause-multiplayer = 多人游戏中无法暂停。
# review
console-toggle = { $feature }: { $on ->
    [true] 开
   *[false] 关
}
# review
console-bind-missing = 请指定按键和命令。
# review
console-bind-bad-key = “{ $key }”不是按键或鼠标按钮。
# review
console-bind-done = { $key } 现在执行“{ $command }”。
# review
console-bind-duplicate = { $key } 已经执行“{ $existing }”；按下时两者都会执行。
# review
console-unbind-missing = 请指定要解除绑定的按键。
# review
console-unbind-done = 已移除按键绑定。
# review
console-savebinds-question = 保存按键绑定可能会让游戏难以操作。要保存 { $count } 个绑定吗？Y/N
# review
console-savebinds-aborted = 未保存按键绑定。
# review
console-prefab-entry = - { $name }（{ $tags }），链接：{ $links }
# review
console-savebinds-done = 已保存按键绑定。
# review
console-savebinds-failed = 无法保存按键绑定：{ $error }
# review
console-dump-failed = 无法写入 { $path }：{ $error }
# review
console-log-folder-failed = 无法创建控制台日志文件夹 { $path }：{ $error }
# review
console-log-write-failed = 无法写入控制台日志 { $path }：{ $error }
# review
console-not-available = “{ $command }”在 Abyssal 中尚不可用。
# review
console-needs-round = “{ $command }”只能在回合中使用。
# review
console-no-tasks = 没有正在运行的后台任务。
# review
console-no-debug-overlay = Abyssal 尚未绘制此调试视图。
# review
console-objective-usage = 用法：objective add|complete|fail|remove <id> [父 id]
# review
console-no-main-menu = 潜艇视图没有可返回的主菜单。
# review
console-kit-missing = 请指定套件：k、m、y、u、f9、f10 或 f11。
# review
console-spawn-failed = 无法生成“{ $name }”：{ $error }
# review
console-spawn-at-cursor = 尚无生成点：已在光标处生成。
# review
console-clipboard-failed = 无法使用剪贴板：{ $error }
# review
console-overlay-fps = FPS：{ $fps }
# review
console-overlay-physics = 物理：{ $rate }
# review
console-debug-wall-damage = 损伤：{ $percent }%
# review
console-overlay-frame = 帧：{ $avg } 毫秒（最大 { $max } 毫秒）
# review
console-feature-los = 视线
# review
console-feature-lighting = 光照
# review
console-feature-debugdraw = 调试绘制
# review
console-feature-debugdrawlos = 视线调试绘制
# review
console-feature-debugwiring = 布线调试模式
# review
console-feature-devmode = 开发者模式
# review
console-feature-debugdrawlocalization = 文本键调试绘制
# review
console-feature-fpscounter = FPS 计数器
# review
console-feature-showperf = 性能统计
# review
console-feature-hudlayoutdebugdraw = HUD 布局调试绘制
# review
console-feature-interactdebugdraw = 交互调试绘制
# review
console-feature-hud = HUD
# review
console-feature-editwater = 水编辑
# review
console-feature-editfire = 放置火焰
# review
console-feature-verboselogging = 详细日志
# review
console-feature-godmode-mainsub = 主潜艇上帝模式
# review
console-crewai-enabled = 船员 AI 已启用
# review
console-crewai-disabled = 船员 AI 已禁用
# review
console-enemyai-enabled = 怪物 AI 已启用
# review
console-enemyai-disabled = 怪物 AI 已禁用
# review
console-monster-restrictions = 怪物目标限制：{ $set }
# review
console-monster-restrictions-bad = “{ $value }”不是目标限制（请使用 None、PlayerCharacters、PlayerSubmarines，以逗号分隔）。

# Video playback (docs/specs/video-playback.md §11.2).
# review
video-open-failed = 无法播放视频 { $path }：{ $reason }
# review
video-intro-failed = 片头视频 { $path } 播放失败；本次运行将关闭片头视频。
# review
video-dlc-ending-failed = 无法加载 Home & Harbor 结局视频 { $path }。
# review
video-not-found = 未找到视频：{ $path }
# review
video-decode-error = 视频 { $path }：无法解码第 { $frame } 帧；等待下一个关键帧。
# review
video-reason-not-found = 找不到文件
# review
video-reason-container = 不是 WebM/Matroska 文件
# review
video-reason-no-video = 没有视频轨道
# review
video-reason-codec = 不支持的视频编解码器 { $codec }
# review
video-reason-file-too-large = 文件过大
# review
video-reason-picture-too-large = 画面过大

# Ballast flora (docs/specs/ballast-flora.md §3.4).
# review
console-ballastflora-infected = 水泵 { $pump } 已在舱室 { $hull } 被 { $prefab } 感染。
# review
console-ballastflora-no-pump = 没有可感染的、无压载植物的压载水泵。
# review
console-ballastflora-unknown = 不存在压载植物“{ $name }”。
# review
console-ballastflora-growthwarp = 压载植物加速生长：接下来的 { $amount } 根枝条在连续的帧中生长。
# review
console-ballastflora-usage = 用法：ballastflora infect [标识符] | ballastflora growthwarp [数量]

# Talents and experience (docs/specs/talents/06-ui.md §7).
# review
console-talent-unknown = 找不到天赋“{ $name }”。
# review
console-talent-given = { $name } 获得了天赋“{ $talent }”。
# review
console-talent-job-unknown = 找不到职业“{ $name }”。
# review
console-talent-no-tree = 职业“{ $name }”没有天赋。
# review
console-experience-missing = 请输入经验值数量。
# review
console-experience-no-info = 该角色无法获得经验值。
# review
console-experience-bad = “{ $value }”不是整数。
# review
console-experience-given = { $name }：已获得 { $amount } 点经验值
# review
console-garden-number = 请输入一个数字。
# review
console-garden-delay = 植物每 { $value } 秒尝试生长一次。
# review
console-garden-speed = 植物的生长速度：{ $value } 倍。
# review
console-garden-health = 已将 { $count } 株植物的生命值设为 { $value }%。
# review
console-tainted-no-gene = 光标下没有遗传物质。
# review
console-tainted-on = 该遗传物质现已被污染。
# review
console-tainted-off = 该遗传物质现已洁净。
# review
console-campaign-teleport-on = 战役地图传送已开启。双击地点即可前往；按住 Alt 会立即加载。
# review
console-campaign-teleport-off = 战役地图传送已关闭。
# review
console-no-campaign = 没有战役。
# review
console-server-command = 服务器命令：{ $line }
