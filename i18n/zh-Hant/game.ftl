# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (zh-Hant).

# review
menu-version = Abyssal { $version }（遊戲 { $game }）
# review
menu-disclaimer = Abyssal 是遊戲引擎的非官方重新實作，需要您擁有原版遊戲。
# review
menu-not-implemented = 尚未實作
# review
settings-remote-content = 從遊戲網站載入新聞
# review
settings-remote-content-tooltip = 在主選單顯示新聞欄，並使用遊戲網站上的垃圾伺服器清單。預設關閉：未經您允許，Abyssal 不會連線任何伺服器。
# review
settings-use-steam = 使用 Steam
# review
settings-use-steam-tooltip = 成就、公共伺服器、好友以及其他玩家的伺服器需要它。Steam 執行時會顯示您正在遊戲並記錄時間。關閉後，Abyssal 完全不會載入 Steam，您可以透過位址加入伺服器。
# review
settings-achievements = Steam 成就
# review
settings-achievements-tooltip = Abyssal 會把您的成就以及行駛公里數等資料告訴 Steam。為此，Steam 會隨遊戲一起啟動。關閉後，Steam 不會得到任何資訊，只在您開啟多人遊戲畫面時才啟動。使用作弊後，在重新啟動遊戲之前無法獲得成就。
# review
steam-off-by-setting = 設定中已關閉 Steam：不顯示公共伺服器和好友。您可以透過位址加入。
# review
steam-off-no-library = 此遊戲副本沒有適用於本系統的 Steam 函式庫：不顯示公共伺服器和好友。您可以透過位址加入。
# review
steam-off-failed = 無法啟動 Steam：不顯示公共伺服器和好友。您可以透過位址加入。
# review
steam-off-logged-off = 您尚未登入 Steam：不顯示公共伺服器和好友。您可以透過位址加入。
# review
settings-recommended = { $name }（建議）
# review
settings-texture-compression-tooltip = 紋理占用的顯示記憶體約為原來的四分之一，肉眼看不出差別。壓縮副本在背景產生，因此從下次啟動起才會見效。

# review
support-title = 支持作者（USDT）
# review
support-copy = 點擊複製地址
# review
support-warning = 請只傳送 USDT，並且只使用地址旁標示的網路。其他幣種或網路的轉帳將會遺失。

# review
mods-folder-readonly = Abyssal 不會修改遊戲資料夾。請在原版遊戲或檔案管理員中進行此操作。
# review
mods-code-not-supported = 此模組包含 C# 程式碼。Abyssal 目前不執行它：只載入其內容檔案。
# review
mods-code-off = 此模組包含未執行的 Lua 指令碼。可以在啟動器的模組頁面中啟用。
# review
mods-code-on = 此模組的 Lua 指令碼會執行。

# review
view-biome-unknown = 未知的生物群系「{ $biome }」。有效的關卡生成識別碼：{ $valid }

# review
circuitbox-filter = 篩選

# review
pause-menu-quit-game = 退出遊戲
# review
pause-menu-quit-game-verification = 退出遊戲？未儲存的進度將會遺失。
# review
round-start-failed =
    無法開始本回合：
    { $error }

    你的存檔未被更改。

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
# review
npc-service-map = Abyssal 尚未實作戰役地圖。

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

# review
gfx-anti-aliasing = 反鋸齒
# review
gfx-anti-aliasing-tooltip = 平滑牆壁、旋轉物體和陰影的鋸齒邊緣。文字和介面保持清晰。原版遊戲沒有此功能。
# review
gfx-anti-aliasing-off = 關閉
# review
gfx-anti-aliasing-fxaa = FXAA（快速）
# review
gfx-anti-aliasing-smaa = SMAA（更好）
# review
gfx-world-resolution = 世界解析度
# review
gfx-world-resolution-tooltip = 以大於視窗的尺寸繪製世界再縮小：畫面最乾淨，但顯示卡負擔最多增加到四倍。原版遊戲沒有此功能。
# review
gfx-world-resolution-window = 與視窗相同
# review
gfx-mipmaps = 多級漸遠紋理
# review
gfx-mipmaps-tooltip = 減少鏡頭拉遠時細小部分的閃爍。多佔用三分之一的顯示記憶體。原版遊戲沒有此功能。

# review
server-start-failed = 無法啟動伺服器：{ $error }

# review
net-mods-code-note = 模組中的程式碼（C#、Lua、WebAssembly）不會被安裝，也不會執行。
# review
net-mods-code-found = 以下模組包含不會執行的程式碼，因此你的遊戲可能與伺服器不同：{ $mods }
# review
net-mods-other-game = 伺服器的遊戲檔案與你的不同。雙方需要相同版本的遊戲。
# review
net-mods-failed = 無法下載模組「{ $mod }」。{ $reason }
# review
net-mods-error-disk = 無法讀取或寫入其檔案。
# review
net-mods-error-large = 它太大了。
# review
net-mods-error-broken = 伺服器傳送的檔案已損壞或不被允許。
# review
net-mods-error-manifest = 無法載入。
# review
net-mods-error-plugin = 它包含伺服器不得傳送的外掛程式。
# review
net-mods-error-hash = 伺服器傳送的模組與它使用的不同。
# review
net-mods-content-failed = 無法使用伺服器的模組載入遊戲：{ $reason }

# review
server-settings-without-effect = * 在 Abyssal 伺服器上尚未生效。

# The Workshop in the Mods tab.
# review
workshop-needs-steam = 熱門模組清單來自 Steam。請啟動 Steam 並登入後查看。
# review
workshop-nothing-found = 沒有符合這些詞的模組。
