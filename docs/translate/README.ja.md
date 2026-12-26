<div align="center">

# Abyssal

**Rust でゼロから書き直した Barotrauma エンジンの再実装**

マルチスレッド · Vulkan による GPU 描画 · オリジナルのコンテンツ、セーブ、MOD と互換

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
> **Abyssal 単体ではゲームとして遊べません。** オリジナルのゲームのコード、グラフィック、サウンド、テキスト、データは一切含まれていません。ご自身でインストールした **Barotrauma**(バージョン 1.15.41.0 または 1.15.40.0)が必要で、Abyssal はすべてのコンテンツをそこから読み込みます。

## ✨ 目標

| | |
|---|---|
| 🎮 **同じゲーム** | 物理、AI、UI、サウンドまで、オリジナルと同じ動作と見た目。 |
| ⚡ **高速** | マルチスレッドのシミュレーションと GPU 描画(wgpu / Vulkan)。 |
| 💾 **セーブの相互互換** | オリジナルのセーブを Abyssal で読み込め、その逆も可能。 |
| 🌐 **マルチプレイ** | オリジナルのネットワークプロトコルを話すため、オリジナルのクライアントと遊べます。 |
| 🧩 **MOD** | コンテンツパッケージ、LuaCs 向けの Lua と C# の MOD、Abyssal 独自の Rust MOD。 |
| 🌍 **全言語対応** | オリジナルが対応している 13 言語。 |

## 🚧 現状

Abyssal は**開発中**です。Linux、Windows、macOS、FreeBSD 用のパッケージは[リリースページ](https://github.com/Kolya62/abyssal/releases)にあります。ゲームの大部分はすでに動きますが、多くはテストと短い起動で確認しただけで、長時間のプレイでは確かめていません。

**動くもの**

- 最初から最後までのシングルプレイヤーキャンペーン。レベル、ミッション、前哨基地、クルーと敵の AI、タレント、双方向のセーブデータを含みます。
- インストールに含まれていれば、DLC の Home & Harbor。最後まで遊んだ人はまだいません。
- 同じバージョンのオリジナルのクライアントやサーバーとのマルチプレイ(サンドボックス、ミッション、キャンペーン)。ゲーム内でホストすることも、ランチャーからサーバーを起動することも、ウィンドウなしで動かすこともできます。
- MOD。コンテンツパッケージ、LuaCs 向けの Lua と C# の MOD、Abyssal 独自の Rust MOD に対応します。Real Sonar と Neurotrauma などで試しました。
- 潜水艦エディターと、オリジナルより簡素なキャラクターエディター。ゲームに使用中のシステム用の Steam ライブラリがあれば、ワークショップの人気 MOD の一覧も使えます。
- 使用中のシステム用の Steam ライブラリがあれば、シングルプレイとサーバーでの Steam 実績。実際のアカウントで獲得を確認したのは 1 つで、残りはテストのみです。設定でオフにできます。

**まだないもの**

- キャラクターエディターでの新規作成と、マウスによるアニメーション調整。ワークショップへの公開。
- 一部の MOD。Soundproof Walls 2.0 は動かず、Enhanced Immersion は一部しか動きません。
- macOS、FreeBSD、ARM64 用のパッケージはビルドしていますが、まだ誰も試していません。

コードを含む MOD は、ランチャーで有効にするまで無効です。C# の MOD は、あなたがコンピューターでできることをすべて実行できます。作者を信頼できるものだけを有効にしてください。

詳しい現状は [`HANDOFF.md`](../../HANDOFF.md)、設計は [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md) を参照してください。

## 🛠️ ビルドと実行

**必要なもの:** 安定版の [Rust](https://rustup.rs) 1.100.1+ ツールチェーン、Vulkan 対応の GPU、Linux または Windows、そしてご自身の Barotrauma のインストール。

Linux でのビルドには C コンパイラーと ALSA および zlib のヘッダーが必要です(Debian と Ubuntu: `sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`)。Windows では Visual Studio の C++ ツールが必要です。

```bash
cargo build --release
```

```bash
# ランチャー(Steam ライブラリからゲームを探します。または ABYSSAL_GAME_DIR を設定)
./target/release/abyssal

# ランチャーを使わずにゲームを起動する
./target/release/abyssal play

# リアクターを稼働させた状態で、潜水艦をテストモードで開く
./target/release/abyssal play --sub Humpback --reactor-on

# インストールとすべてのコンテンツパッケージを検査する
./target/release/abyssal check-install

# ウィンドウなしのサーバー
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

ゲームのフォルダーは `--game-dir <DIR>` または環境変数 `ABYSSAL_GAME_DIR` で指定できます。

Windows 版のゲームには Linux 用の Steam ライブラリが含まれていません。Linux で Windows 版を使いながら Steam を利用するには、Linux 版のゲームの `libsteam_api64.so` を `~/.local/share/abyssal/steam` に置いてください。

C# の MOD には、.NET 8 ランタイムと Abyssal 側のアセンブリも必要です。次のコマンドでアセンブリをビルドします(.NET 8 SDK が必要です)。

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 コントリビュート

貢献を歓迎します。[`CONTRIBUTING.md`](../../CONTRIBUTING.md)(参加条件、作業の進め方、チェック、バグ報告の方法)と [`AGENTS.md`](../../AGENTS.md)(オリジナルを扱う際の法的ルールを含む規則)をお読みください。バグ報告には再現手順が必須です。

## ⚖️ 免責事項

Abyssal は非公式のファンプロジェクトです。FakeFish、Undertow Games、Daedalic Entertainment が制作、承認、支援しているものではありません。Barotrauma は各権利者の商標です。オリジナルのゲームのコンテンツはすべて権利者に帰属し、ユーザー自身のインストールからのみ使用されます。

## 📄 ライセンス

Abyssal はフリーソフトウェアです。Free Software Foundation が公開する GNU General Public License のバージョン 3、または(あなたの選択により)それ以降のバージョンの条件に従って、再配布および/または改変できます。`COPYING`(https://www.gnu.org/licenses/gpl-3.0.txt の本文)を参照してください。法的に有効なのは英語のライセンス本文です。

追加の許可として、Abyssal は Steamworks SDK と組み合わせることができます([`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md) を参照)。

## 👥 作者

[`AUTHORS.md`](../../AUTHORS.md) を参照してください。
