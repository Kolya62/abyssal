<div align="center">

# Abyssal

**Rust でゼロから書き直した Barotrauma エンジンの再実装**

マルチスレッド · Vulkan による GPU 描画 · オリジナルのコンテンツ、セーブ、MOD と互換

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
**日本語** ·
[한국어](README.ko.md) ·
[Polski](README.pl.md) ·
[Português (Brasil)](README.pt-BR.md) ·
[Русский](README.ru.md) ·
[Türkçe](README.tr.md) ·
[简体中文](README.zh-Hans.md) ·
[繁體中文](README.zh-Hant.md)

</div>

---

> [!NOTE]
> これは翻訳です。正式な版は[英語の README](../../README.md)です。

> [!IMPORTANT]
> **Abyssal 単体ではゲームとして遊べません。** オリジナルのゲームのコード、グラフィック、サウンド、テキスト、データは一切含まれていません。ご自身でインストールした **Barotrauma**(バージョン 1.15.40.0)が必要で、Abyssal はすべてのコンテンツをそこから読み込みます。

## ✨ 目標

| | |
|---|---|
| 🎮 **同じゲーム** | 物理、AI、UI、サウンドまで、オリジナルと同じ動作と見た目。 |
| ⚡ **高速** | マルチスレッドのシミュレーションと GPU 描画(wgpu / Vulkan)。 |
| 💾 **セーブの相互互換** | オリジナルのセーブを Abyssal で読み込め、その逆も可能。 |
| 🌐 **マルチプレイ** | オリジナルのネットワークプロトコルを話すため、オリジナルのクライアントと遊べます。 |
| 🧩 **MOD** | XML のコンテンツパッケージと、C# および Lua のコード MOD。 |
| 🌍 **全言語対応** | オリジナルが対応している 13 言語。 |

## 🚧 現状

Abyssal は**開発初期**の段階です。現在は潜水艦をテストモードで開いて、その中で遊べます。

- 物理、水、酸素と気圧、火災、電力網と機械
- アニメーション、体力、状態異常、インベントリを備えたキャラクター
- 武器、タレット、修理ツール、機械のインターフェース、製作機、ソナー
- 命令を受けるクルー、チャット、クルーの AI、配線と回路ボックス
- デバッグコンソール(F3)とロード画面

レベル、キャンペーン、マルチプレイ、コード MOD は今後対応します。詳しい現状は [`HANDOFF.md`](../../HANDOFF.md)、設計は [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md) を参照してください。

## 🛠️ ビルドと実行

**必要なもの:** 安定版の [Rust](https://rustup.rs) 1.100.1+ ツールチェーン、Vulkan 対応の GPU、Linux または Windows、そしてご自身の Barotrauma のインストール。

```bash
cargo build --release
```

```bash
# ランチャー(Steam ライブラリからゲームを探します。または ABYSSAL_GAME_DIR を設定)
./target/release/abyssal

# リアクターを稼働させた状態で、潜水艦をテストモードで開く
./target/release/abyssal play --sub Humpback --reactor-on

# インストールとすべてのコンテンツパッケージを検査する
./target/release/abyssal check-install
```

ゲームのフォルダーは `--game-dir <DIR>` または環境変数 `ABYSSAL_GAME_DIR` で指定できます。

## 🤝 コントリビュート

貢献を歓迎します。[`CONTRIBUTING.md`](../../CONTRIBUTING.md)(参加条件、作業の進め方、チェック、バグ報告の方法)と [`AGENTS.md`](../../AGENTS.md)(オリジナルを扱う際の法的ルールを含む規則)をお読みください。バグ報告には再現手順が必須です。

## ⚖️ 免責事項

Abyssal は非公式のファンプロジェクトです。FakeFish、Undertow Games、Daedalic Entertainment が制作、承認、支援しているものではありません。Barotrauma は各権利者の商標です。オリジナルのゲームのコンテンツはすべて権利者に帰属し、ユーザー自身のインストールからのみ使用されます。

## 📄 ライセンス

Abyssal はフリーソフトウェアです。Free Software Foundation が公開する GNU General Public License のバージョン 3、または(あなたの選択により)それ以降のバージョンの条件に従って、再配布および/または改変できます。`COPYING`(https://www.gnu.org/licenses/gpl-3.0.txt の本文)を参照してください。法的に有効なのは英語のライセンス本文です。

追加の許可として、Abyssal は Steamworks SDK と組み合わせることができます([`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md) を参照)。

## 👥 作者

[`AUTHORS.md`](../../AUTHORS.md) を参照してください。
