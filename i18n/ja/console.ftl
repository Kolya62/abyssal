# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (ja): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

# review
console-no-tokens = 「{ $line }」には実行するものがありません。
# review
console-unknown-command = 不明なコマンド「{ $name }」。help で一覧を表示します。
# review
console-help-unknown = 「{ $name }」というコマンドはありません。
# review
console-cheat-required = 「{ $command }」はチートコマンドです。先に enablecheats でチートを有効にしてください。
# review
console-cheat-achievements = チートを有効にすると、ゲームを再起動するまで実績が無効になります。
# review
console-cheats-enabled = チートコマンドが有効です。
# review
console-achievements-off = このセッションの残りは実績が無効です。
# review
console-not-permitted = 「{ $name }」を使う権限がありません。
# review
console-sent-to-server = サーバーに送信: { $line }
# review
console-warning = 警告: { $text }
# review
console-inner-exception = 原因: { $text }
# review
console-no-matching-character = 一致するキャラクターがいません。
# review
console-several-characters = 複数のキャラクターが一致します。0 から { $max } の番号を付けて選んでください。
# review
console-character-index-range = 番号が範囲外です。0 から { $max } を使ってください。
# review
console-character-you = { $name }（あなた）
# review
console-no-controlled-character = キャラクターを操作していません。
# review
console-give-no-item = 渡すアイテムを指定してください。
# review
console-item-not-found = アイテム「{ $item }」はありません。
# review
console-item-did-you-mean = 「{ $name }」のことですか？
# review
console-item-quote-hint = 空白を含む名前は引用符で囲んでください: spawnitem "{ $name }"
# review
console-item-spawn-failed = アイテムの生成に失敗しました（引数: { $args }）。
# review
console-spawn-bad-team = 「{ $value }」はチームではありません。
# review
console-spawn-bad-crew-flag = 「{ $value }」を「乗組員に追加」として読めません。{ $default } を使います。
# review
console-teleport-not-in-round = テレポートはラウンド中のみ使えます。
# review
console-teleport-unknown-location = 不明なテレポート先「{ $location }」。
# review
console-teleport-no-character = テレポートする対象がいません。引数を確認してください。
# review
console-godmode-on = { $name } のゴッドモード: オン
# review
console-godmode-off = { $name } のゴッドモード: オフ
# review
console-affliction-no-strength = 症状の強さを指定してください。
# review
console-affliction-unknown = 不明な症状「{ $name }」。
# review
console-affliction-bad-strength = 「{ $value }」は有効な強さではありません。
# review
console-healed = { $name }: ダメージと一般的な症状を除去しました
# review
console-healed-all = { $name }: すべての症状を除去しました
# review
console-killed = { $name }: 死亡
# review
console-freecam-on = フリーカメラ: オン
# review
console-freecam-off = フリーカメラ: オフ
# review
console-freecam-lost-character = 前のキャラクターに戻れません。死亡しているか、存在しません。
# review
console-pause-state = { $paused ->
    [true] ゲームを一時停止しました
   *[false] ゲームを再開しました
}
# review
console-pause-multiplayer = マルチプレイでは一時停止できません。
# review
console-toggle = { $feature }: { $on ->
    [true] オン
   *[false] オフ
}
# review
console-bind-missing = キーとコマンドを指定してください。
# review
console-bind-bad-key = 「{ $key }」はキーでもマウスボタンでもありません。
# review
console-bind-done = { $key } で「{ $command }」を実行するようになりました。
# review
console-bind-duplicate = { $key } はすでに「{ $existing }」を実行します。押すと両方が実行されます。
# review
console-unbind-missing = 解除するキーを指定してください。
# review
console-unbind-done = キーの割り当てを削除しました。
# review
console-savebinds-question = キーの割り当てを保存すると操作が難しくなることがあります。{ $count } 件を保存しますか？ Y/N
# review
console-savebinds-aborted = キーの割り当ては保存されませんでした。
# review
console-prefab-entry = - { $name }（{ $tags }）、リンク: { $links }
# review
console-savebinds-done = キーの割り当てを保存しました。
# review
console-savebinds-failed = キーの割り当てを保存できませんでした: { $error }
# review
console-dump-failed = { $path } に書き込めませんでした: { $error }
# review
console-log-folder-failed = コンソールログのフォルダー { $path } を作成できませんでした: { $error }
# review
console-log-write-failed = コンソールログ { $path } を書き込めませんでした: { $error }
# review
console-not-available = 「{ $command }」は Abyssal ではまだ使えません。
# review
console-needs-round = 「{ $command }」はラウンド中のみ使えます。
# review
console-no-tasks = 実行中のバックグラウンドタスクはありません。
# review
console-no-debug-overlay = Abyssal はこのデバッグ表示をまだ描画しません。
# review
console-objective-usage = 使い方: objective add|complete|fail|remove <id> [親 id]
# review
console-no-main-menu = 潜水艦ビューには戻るメインメニューがありません。
# review
console-kit-missing = キットを指定してください: k、m、y、u、f9、f10、f11。
# review
console-spawn-failed = 「{ $name }」を生成できませんでした: { $error }
# review
console-spawn-at-cursor = スポーン地点がまだないため、カーソル位置に生成しました。
# review
console-clipboard-failed = クリップボードを使えませんでした: { $error }
# review
console-overlay-fps = FPS: { $fps }
# review
console-overlay-physics = 物理: { $rate }
# review
console-debug-wall-damage = ダメージ: { $percent }%
# review
console-overlay-frame = フレーム: { $avg } ms（最大 { $max } ms）
# review
console-feature-los = 視線
# review
console-feature-lighting = ライティング
# review
console-feature-debugdraw = デバッグ描画
# review
console-feature-debugdrawlos = 視線のデバッグ描画
# review
console-feature-debugwiring = 配線デバッグモード
# review
console-feature-devmode = 開発者モード
# review
console-feature-debugdrawlocalization = テキストキーのデバッグ描画
# review
console-feature-fpscounter = FPS カウンター
# review
console-feature-showperf = パフォーマンス統計
# review
console-feature-hudlayoutdebugdraw = HUD レイアウトのデバッグ描画
# review
console-feature-interactdebugdraw = インタラクションのデバッグ描画
# review
console-feature-hud = HUD
# review
console-feature-editwater = 水の編集
# review
console-feature-editfire = 火の配置
# review
console-feature-verboselogging = 詳細ログ
# review
console-feature-godmode-mainsub = メイン潜水艦のゴッドモード
# review
console-crewai-enabled = 乗組員AIを有効にしました
# review
console-crewai-disabled = 乗組員AIを無効にしました
# review
console-enemyai-enabled = モンスターAIを有効にしました
# review
console-enemyai-disabled = モンスターAIを無効にしました
# review
console-monster-restrictions = モンスターの標的制限: { $set }
# review
console-monster-restrictions-bad = 「{ $value }」は標的制限ではありません（None、PlayerCharacters、PlayerSubmarines をカンマ区切りで指定）。

# Video playback (docs/specs/video-playback.md §11.2).
# review
video-open-failed = 動画 { $path } を再生できませんでした: { $reason }
# review
video-intro-failed = イントロ動画 { $path } の再生に失敗しました。このセッションではイントロ動画をオフにします。
# review
video-dlc-ending-failed = Home & Harbor のエンディング動画 { $path } を読み込めませんでした。
# review
video-not-found = 動画が見つかりません: { $path }
# review
video-decode-error = 動画 { $path }: フレーム { $frame } をデコードできませんでした。次のキーフレームを待ちます。
# review
video-reason-not-found = ファイルが見つかりません
# review
video-reason-container = WebM/Matroska ファイルではありません
# review
video-reason-no-video = 映像トラックがありません
# review
video-reason-codec = 未対応の映像コーデック { $codec }
# review
video-reason-file-too-large = ファイルが大きすぎます
# review
video-reason-picture-too-large = 画像が大きすぎます

# Ballast flora (docs/specs/ballast-flora.md §3.4).
# review
console-ballastflora-infected = ポンプ { $pump } が区画 { $hull } で { $prefab } に感染しました。
# review
console-ballastflora-no-pump = 感染させられるバラストフローラのないバラストポンプがありません。
# review
console-ballastflora-unknown = バラストフローラ「{ $name }」はありません。
# review
console-ballastflora-growthwarp = バラストフローラの成長加速: 次の { $amount } 本の枝が連続したティックで成長します。
# review
console-ballastflora-usage = 使い方: ballastflora infect [識別子] | ballastflora growthwarp [数]

# Talents and experience (docs/specs/talents/06-ui.md §7).
# review
console-talent-unknown = タレント「{ $name }」が見つかりません。
# review
console-talent-given = { $name } がタレント「{ $talent }」を習得しました。
# review
console-talent-job-unknown = 職業「{ $name }」が見つかりません。
# review
console-talent-no-tree = 職業「{ $name }」にはタレントがありません。
# review
console-experience-missing = 経験値の量を指定してください。
# review
console-experience-no-info = このキャラクターは経験値を得られません。
# review
console-experience-bad = 「{ $value }」は整数ではありません。
# review
console-experience-given = { $name }: 経験値 { $amount } を追加しました
# review
console-garden-number = 数値を指定してください。
# review
console-garden-delay = 植物は { $value } 秒ごとに成長を試みます。
# review
console-garden-speed = 植物の生育速度: { $value } 倍。
# review
console-garden-health = { $count } 本の植物の体力を { $value } % にしました。
# review
console-tainted-no-gene = カーソルの下に遺伝物質がありません。
# review
console-tainted-on = 遺伝物質は汚染されました。
# review
console-tainted-off = 遺伝物質は清浄になりました。
# review
console-campaign-teleport-on = キャンペーンマップでのテレポートが有効です。場所をダブルクリックすると移動し、Altを押しながらだとすぐに読み込みます。
# review
console-campaign-teleport-off = キャンペーンマップでのテレポートは無効です。
# review
console-no-campaign = キャンペーンがありません。
# review
console-server-command = サーバーコマンド: { $line }
