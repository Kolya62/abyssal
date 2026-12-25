# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (zh-Hant): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

# review
console-no-tokens = 「{ $line }」中沒有可執行的內容。
# review
console-unknown-command = 未知指令「{ $name }」。輸入 help 查看清單。
# review
console-help-unknown = 沒有名為「{ $name }」的指令。
# review
console-cheat-required = 「{ $command }」是作弊指令。請先用 enablecheats 開啟作弊。
# review
console-cheat-achievements = 開啟作弊後，在重新啟動遊戲前成就將被停用。
# review
console-cheats-enabled = 作弊指令已開啟。
# review
console-achievements-off = 本次工作階段剩餘時間內成就已停用。
# review
console-not-permitted = 你沒有使用「{ $name }」的權限。
# review
console-sent-to-server = 已傳送到伺服器：{ $line }
# review
console-warning = 警告：{ $text }
# review
console-inner-exception = 原因：{ $text }
# review
console-no-matching-character = 沒有符合的角色。
# review
console-several-characters = 有多個角色符合。請加上 0 到 { $max } 的編號來選擇。
# review
console-character-index-range = 編號超出範圍。請使用 0 到 { $max }。
# review
console-character-you = { $name }（你）
# review
console-no-controlled-character = 你沒有在控制角色。
# review
console-give-no-item = 請指定要給予的物品。
# review
console-item-not-found = 沒有物品「{ $item }」。
# review
console-item-did-you-mean = 是不是「{ $name }」？
# review
console-item-quote-hint = 含空格的名稱請加引號：spawnitem "{ $name }"
# review
console-item-spawn-failed = 生成物品失敗（參數：{ $args }）。
# review
console-spawn-bad-team = 「{ $value }」不是陣營。
# review
console-spawn-bad-crew-flag = 無法將「{ $value }」讀作「加入船員」；使用 { $default }。
# review
console-teleport-not-in-round = 只能在回合中傳送。
# review
console-teleport-unknown-location = 未知的傳送位置「{ $location }」。
# review
console-teleport-no-character = 沒有可傳送的對象；請檢查參數。
# review
console-godmode-on = { $name } 的上帝模式：開
# review
console-godmode-off = { $name } 的上帝模式：關
# review
console-affliction-no-strength = 請指定病症的強度。
# review
console-affliction-unknown = 未知病症「{ $name }」。
# review
console-affliction-bad-strength = 「{ $value }」不是有效的強度。
# review
console-healed = { $name }：已清除傷害和常見病症
# review
console-healed-all = { $name }：已清除所有病症
# review
console-killed = { $name }：已死亡
# review
console-freecam-on = 自由視角：開
# review
console-freecam-off = 自由視角：關
# review
console-freecam-lost-character = 無法返回之前的角色：角色已死亡或不存在。
# review
console-pause-state = { $paused ->
    [true] 遊戲已暫停
   *[false] 遊戲已繼續
}
# review
console-pause-multiplayer = 多人遊戲中無法暫停。
# review
console-toggle = { $feature }: { $on ->
    [true] 開
   *[false] 關
}
# review
console-bind-missing = 請指定按鍵和指令。
# review
console-bind-bad-key = 「{ $key }」不是按鍵或滑鼠按鈕。
# review
console-bind-done = { $key } 現在執行「{ $command }」。
# review
console-bind-duplicate = { $key } 已經執行「{ $existing }」；按下時兩者都會執行。
# review
console-unbind-missing = 請指定要解除綁定的按鍵。
# review
console-unbind-done = 已移除按鍵綁定。
# review
console-savebinds-question = 儲存按鍵綁定可能會讓遊戲難以操作。要儲存 { $count } 個綁定嗎？Y/N
# review
console-savebinds-aborted = 未儲存按鍵綁定。
# review
console-prefab-entry = - { $name }（{ $tags }），連結：{ $links }
# review
console-savebinds-done = 已儲存按鍵綁定。
# review
console-savebinds-failed = 無法儲存按鍵綁定：{ $error }
# review
console-dump-failed = 無法寫入 { $path }：{ $error }
# review
console-log-folder-failed = 無法建立主控台記錄資料夾 { $path }：{ $error }
# review
console-log-write-failed = 無法寫入主控台記錄 { $path }：{ $error }
# review
console-not-available = 「{ $command }」在 Abyssal 中尚不可用。
# review
console-needs-round = 「{ $command }」只能在回合中使用。
# review
console-no-tasks = 沒有正在執行的背景工作。
# review
console-no-debug-overlay = Abyssal 尚未繪製此除錯檢視。
# review
console-objective-usage = 用法：objective add|complete|fail|remove <id> [父 id]
# review
console-no-main-menu = 潛艇檢視沒有可返回的主選單。
# review
console-kit-missing = 請指定套件：k、m、y、u、f9、f10 或 f11。
# review
console-spawn-failed = 無法生成「{ $name }」：{ $error }
# review
console-spawn-at-cursor = 尚無生成點：已在游標處生成。
# review
console-clipboard-failed = 無法使用剪貼簿：{ $error }
# review
console-overlay-fps = FPS：{ $fps }
# review
console-overlay-physics = 物理：{ $rate }
# review
console-debug-wall-damage = 損傷：{ $percent }%
# review
console-overlay-frame = 影格：{ $avg } 毫秒（最大 { $max } 毫秒）
# review
console-feature-los = 視線
# review
console-feature-lighting = 光照
# review
console-feature-debugdraw = 除錯繪製
# review
console-feature-debugdrawlos = 視線除錯繪製
# review
console-feature-debugwiring = 佈線除錯模式
# review
console-feature-devmode = 開發者模式
# review
console-feature-debugdrawlocalization = 文字鍵除錯繪製
# review
console-feature-fpscounter = FPS 計數器
# review
console-feature-showperf = 效能統計
# review
console-feature-hudlayoutdebugdraw = HUD 版面除錯繪製
# review
console-feature-interactdebugdraw = 互動除錯繪製
# review
console-feature-hud = HUD
# review
console-feature-editwater = 水編輯
# review
console-feature-editfire = 放置火焰
# review
console-feature-verboselogging = 詳細記錄
# review
console-feature-godmode-mainsub = 主潛艇上帝模式
# review
console-crewai-enabled = 船員 AI 已啟用
# review
console-crewai-disabled = 船員 AI 已停用
# review
console-enemyai-enabled = 怪物 AI 已啟用
# review
console-enemyai-disabled = 怪物 AI 已停用
# review
console-monster-restrictions = 怪物目標限制：{ $set }
# review
console-monster-restrictions-bad = 「{ $value }」不是目標限制（請使用 None、PlayerCharacters、PlayerSubmarines，以逗號分隔）。

# Video playback (docs/specs/video-playback.md §11.2).
# review
video-open-failed = 無法播放影片 { $path }：{ $reason }
# review
video-intro-failed = 片頭影片 { $path } 播放失敗；本次執行將關閉片頭影片。
# review
video-dlc-ending-failed = 無法載入 Home & Harbor 結局影片 { $path }。
# review
video-not-found = 找不到影片：{ $path }
# review
video-decode-error = 影片 { $path }：無法解碼第 { $frame } 格；等待下一個關鍵格。
# review
video-reason-not-found = 找不到檔案
# review
video-reason-container = 不是 WebM/Matroska 檔案
# review
video-reason-no-video = 沒有影片軌道
# review
video-reason-codec = 不支援的影片編解碼器 { $codec }
# review
video-reason-file-too-large = 檔案過大
# review
video-reason-picture-too-large = 畫面過大

# Ballast flora (docs/specs/ballast-flora.md §3.4).
# review
console-ballastflora-infected = 水泵 { $pump } 已在艙室 { $hull } 被 { $prefab } 感染。
# review
console-ballastflora-no-pump = 沒有可感染的、無壓艙植物的壓艙水泵。
# review
console-ballastflora-unknown = 不存在壓艙植物「{ $name }」。
# review
console-ballastflora-growthwarp = 壓艙植物加速生長：接下來的 { $amount } 根枝條在連續的幀中生長。
# review
console-ballastflora-usage = 用法：ballastflora infect [識別碼] | ballastflora growthwarp [數量]

# Talents and experience (docs/specs/talents/06-ui.md §7).
# review
console-talent-unknown = 找不到天賦「{ $name }」。
# review
console-talent-given = { $name } 獲得了天賦「{ $talent }」。
# review
console-talent-job-unknown = 找不到職業「{ $name }」。
# review
console-talent-no-tree = 職業「{ $name }」沒有天賦。
# review
console-experience-missing = 請輸入經驗值數量。
# review
console-experience-no-info = 該角色無法獲得經驗值。
# review
console-experience-bad = 「{ $value }」不是整數。
# review
console-experience-given = { $name }：已獲得 { $amount } 點經驗值
# review
console-garden-number = 請輸入一個數字。
# review
console-garden-delay = 植物每 { $value } 秒嘗試生長一次。
# review
console-garden-speed = 植物的生長速度：{ $value } 倍。
# review
console-garden-health = 已將 { $count } 株植物的生命值設為 { $value }%。
# review
console-tainted-no-gene = 游標下沒有遺傳物質。
# review
console-tainted-on = 該遺傳物質現已被汙染。
# review
console-tainted-off = 該遺傳物質現已潔淨。
# review
console-campaign-teleport-on = 戰役地圖傳送已開啟。雙擊地點即可前往；按住 Alt 會立即載入。
# review
console-campaign-teleport-off = 戰役地圖傳送已關閉。
# review
console-no-campaign = 沒有戰役。
# review
console-server-command = 伺服器命令：{ $line }
