<div align="center">

# Abyssal

**Barotrauma motorunun Rust ile sıfırdan yeniden yazımı**

Çok iş parçacıklı · Vulkan ile GPU'da çizim · Orijinalin içerik, kayıt ve modlarıyla uyumlu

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
**Türkçe** ·
[简体中文](README.zh-Hans.md) ·
[繁體中文](README.zh-Hant.md)

</div>

---

> [!NOTE]
> Bu bir çeviridir. Esas sürüm [İngilizce README](../../README.md)'dir.

> [!IMPORTANT]
> **Abyssal tek başına bir oyun değildir.** Orijinal oyunun hiçbir kodunu, görselini, sesini, metnini veya verisini içermez. Kendi kurulu **Barotrauma** kopyanız (sürüm 1.15.40.0) gerekir; Abyssal tüm içeriği oradan yükler.

## ✨ Hedefler

| | |
|---|---|
| 🎮 **Aynı oyun** | Orijinal gibi davranır ve görünür: fizik, yapay zekâ, arayüz ve sesler. |
| ⚡ **Hızlı** | Çok iş parçacıklı simülasyon ve GPU'da çizim (wgpu / Vulkan). |
| 💾 **İki yönlü kayıtlar** | Orijinalin kayıtları Abyssal'da açılır, tersi de geçerlidir. |
| 🌐 **Çok oyunculu** | Orijinalin ağ protokolünü konuşur, bu yüzden orijinal istemcilerle oynayabilir. |
| 🧩 **Modlar** | XML içerik paketleri ile C# ve Lua kod modları. |
| 🌍 **Tüm diller** | Orijinalin desteklediği 13 dil. |

## 🚧 Durum

Abyssal **erken geliştirme** aşamasındadır. Şu anda bir denizaltıyı test modunda açıp içinde oynayabilirsiniz:

- fizik, su, oksijen ve basınç, yangın, güç şebekeleri ve makineler;
- animasyon, sağlık, rahatsızlıklar ve envanter ile karakterler;
- silahlar, taretler, onarım aletleri, makine arayüzleri, üretici makineler, sonar;
- emirlerle mürettebat, sohbet, mürettebat yapay zekâsı, kablolama ve devre kutuları;
- hata ayıklama konsolu (F3) ve yükleme ekranı.

Bölümler, sefer modu, çok oyunculu ve kod modları daha sonra gelecek. Ayrıntılı durum [`HANDOFF.md`](../../HANDOFF.md) dosyasında, tasarım ise [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md) dosyasındadır.

## 🛠️ Derleme ve çalıştırma

**Gerekenler:** kararlı [Rust](https://rustup.rs) 1.100.1+ araç zinciri, Vulkan destekli bir ekran kartı, Linux veya Windows ve kendi Barotrauma kurulumunuz.

```bash
cargo build --release
```

```bash
# Başlatıcı (oyunu Steam kütüphanenizde bulur ya da ABYSSAL_GAME_DIR ayarlayın)
./target/release/abyssal

# Bir denizaltıyı test modunda, reaktör çalışırken açın
./target/release/abyssal play --sub Humpback --reactor-on

# Kurulumunuzu ve tüm içerik paketlerini denetleyin
./target/release/abyssal check-install
```

Oyun klasörünü göstermek için `--game-dir <DIR>` veya `ABYSSAL_GAME_DIR` ortam değişkenini kullanın.

## 🤝 Katkıda bulunma

Katkılarınızı bekliyoruz. Lütfen [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (gereksinimler, çalışma şekli, denetimler, hata bildirimi) ve [`AGENTS.md`](../../AGENTS.md) (orijinalle çalışmanın hukuki kuralları dahil tüm kurallar) dosyalarını okuyun. Hata bildirimleri yeniden üretme adımlarını içermelidir.

## ⚖️ Sorumluluk reddi

Abyssal resmî olmayan bir hayran projesidir. FakeFish, Undertow Games veya Daedalic Entertainment tarafından yapılmamış, onaylanmamış ve desteklenmemektedir. Barotrauma, ilgili sahiplerinin ticari markasıdır. Orijinal oyunun tüm içeriği sahiplerine aittir ve yalnızca kullanıcının kendi kurulumundan kullanılır.

## 📄 Lisans

Abyssal özgür yazılımdır: Free Software Foundation tarafından yayımlanan GNU Genel Kamu Lisansı'nın 3. sürümü veya (tercihinize göre) daha sonraki herhangi bir sürümü koşullarında yeniden dağıtabilir ve/veya değiştirebilirsiniz. Bkz. `COPYING` (metin: https://www.gnu.org/licenses/gpl-3.0.txt). Hukuken geçerli olan lisansın İngilizce metnidir.

Ek bir izin olarak Abyssal, Steamworks SDK ile birleştirilebilir (bkz. [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Yazarlar

Bkz. [`AUTHORS.md`](../../AUTHORS.md).
