# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (ja).

# review
menu-version = Abyssal { $version }（ゲーム { $game }）
# review
menu-disclaimer = Abyssal はゲームエンジンの非公式な再実装です。オリジナルのゲームをお持ちである必要があります。
# review
menu-not-implemented = 未実装
# review
settings-remote-content = ゲームのウェブサイトからニュースを読み込む
# review
settings-remote-content-tooltip = メインメニューにニュース欄を表示し、ゲームのウェブサイトのスパムサーバーリストを使用します。既定ではオフです。許可なしに Abyssal がサーバーへ接続することはありません。
# review
settings-use-steam = Steam を使う
# review
settings-use-steam-tooltip = 実績、公開サーバー、フレンド、他のプレイヤーのサーバーに必要です。Steam の動作中はプレイ中と表示され、時間が記録されます。オフにすると Abyssal は Steam を一切読み込まず、サーバーにはアドレスで参加します。
# review
settings-achievements = Steam 実績
# review
settings-achievements-tooltip = Abyssal は実績と、移動した距離などの数値を Steam に伝えます。そのため Steam はゲームと同時に起動します。オフにすると Steam には何も伝えず、マルチプレイ画面を開いたときにだけ起動します。チートを使った後は、ゲームを再起動するまで実績を獲得できません。
# review
steam-off-by-setting = 設定で Steam がオフになっています。公開サーバーとフレンドは表示されません。アドレスで参加できます。
# review
steam-off-no-library = このゲームにはこのシステム用の Steam ライブラリがありません。公開サーバーとフレンドは表示されません。アドレスで参加できます。
# review
steam-off-failed = Steam を起動できませんでした。公開サーバーとフレンドは表示されません。アドレスで参加できます。
# review
steam-off-logged-off = Steam にログオンしていません。公開サーバーとフレンドは表示されません。アドレスで参加できます。
# review
settings-recommended = { $name }（推奨）
# review
settings-texture-compression-tooltip = テクスチャのビデオメモリ使用量が約4分の1になり、見た目の違いは分かりません。圧縮データは裏で作成されるため、効果は次回の起動から表れます。

# review
support-title = 作者を支援する（USDT）
# review
support-copy = クリックしてアドレスをコピー
# review
support-warning = USDT のみを、アドレスの横に表示されたネットワークでのみ送金してください。他の通貨やネットワークで送ると失われます。

# review
mods-folder-readonly = Abyssal はゲームフォルダーを変更しません。オリジナルのゲームかファイルマネージャーで行ってください。
# review
mods-code-not-supported = この MOD には C# コードが含まれています。Abyssal はまだ実行しません。コンテンツファイルのみ読み込まれます。
# review
mods-code-off = この MOD には実行されていない Lua スクリプトが含まれています。ランチャーの MOD 画面で有効にできます。
# review
mods-code-on = この MOD の Lua スクリプトは実行されます。

# review
view-biome-unknown = 不明なバイオーム「{ $biome }」。有効なレベル生成の識別子: { $valid }

# review
circuitbox-filter = フィルター

# review
pause-menu-quit-game = ゲームを終了
# review
pause-menu-quit-game-verification = ゲームを終了しますか？保存されていない進行状況は失われます。
# review
round-start-failed =
    ラウンドを開始できませんでした:
    { $error }

    セーブデータは変更されていません。

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
# review
npc-service-map = キャンペーンマップはAbyssalではまだ実装されていません。

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

# review
gfx-anti-aliasing = アンチエイリアス
# review
gfx-anti-aliasing-tooltip = 壁、回転した物体、影のギザギザを滑らかにします。文字とインターフェースはくっきりしたままです。オリジナルのゲームにはない機能です。
# review
gfx-anti-aliasing-off = オフ
# review
gfx-anti-aliasing-fxaa = FXAA（高速）
# review
gfx-anti-aliasing-smaa = SMAA（高品質）
# review
gfx-world-resolution = ワールドの解像度
# review
gfx-world-resolution-tooltip = ワールドをウィンドウより大きく描いて縮小します。最もきれいな画像になりますが、グラフィックカードの負荷は最大4倍です。オリジナルのゲームにはない機能です。
# review
gfx-world-resolution-window = ウィンドウと同じ
# review
gfx-mipmaps = ミップマップ
# review
gfx-mipmaps-tooltip = カメラが遠いときの細部のちらつきを抑えます。グラフィックメモリを3分の1多く使います。オリジナルのゲームにはない機能です。

# review
server-start-failed = サーバーを起動できませんでした: { $error }

# review
net-mods-code-note = MOD内のコード（C#、Lua、WebAssembly）はインストールも実行もされません。
# review
net-mods-code-found = 次のMODには実行されないコードが含まれているため、サーバーのゲームと異なる場合があります: { $mods }
# review
net-mods-other-game = サーバーのゲームファイルがあなたのものと一致しません。両方で同じバージョンのゲームが必要です。
# review
net-mods-failed = MOD「{ $mod }」をダウンロードできませんでした。{ $reason }
# review
net-mods-error-disk = ファイルの読み書きに失敗しました。
# review
net-mods-error-large = サイズが大きすぎます。
# review
net-mods-error-broken = サーバーから届いたファイルは破損しているか、許可されていません。
# review
net-mods-error-manifest = 読み込めません。
# review
net-mods-error-plugin = サーバーが送信してはならないプラグインが含まれています。
# review
net-mods-error-hash = サーバーが使用しているMODとは別のものが届きました。
# review
net-mods-content-failed = サーバーのMODでゲームを読み込めませんでした: { $reason }

# review
server-settings-without-effect = * Abyssalのサーバーではまだ効果がありません。

# The Workshop in the Mods tab.
# review
workshop-needs-steam = 人気の Mod の一覧は Steam から取得します。Steam を起動してログインしてください。
# review
workshop-nothing-found = この言葉に合う Mod はありません。
