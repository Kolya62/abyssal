<div align="center">

# Abyssal

**Barotrauma motorunun Rust ile sıfırdan yeniden yazımı**

Çok iş parçacıklı · Vulkan ile GPU'da çizim · Orijinalin içerik, kayıt ve modlarıyla uyumlu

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
**Türkçe** ·
[简体中文](README.zh-Hans.md) ·
[繁體中文](README.zh-Hant.md)

</div>

---

> [!NOTE]
> Bu bir çeviridir. Esas sürüm [İngilizce README](../../README.md)'dir.

> [!IMPORTANT]
> **Abyssal tek başına bir oyun değildir.** Orijinal oyunun hiçbir kodunu, görselini, sesini, metnini veya verisini içermez. Kendi kurulu **Barotrauma** kopyanız (sürüm 1.15.41.0 veya 1.15.40.0) gerekir; Abyssal tüm içeriği oradan yükler.

## ✨ Hedefler

| | |
|---|---|
| 🎮 **Aynı oyun** | Orijinal gibi davranır ve görünür: fizik, yapay zekâ, arayüz ve sesler. |
| ⚡ **Hızlı** | Çok iş parçacıklı simülasyon ve GPU'da çizim (wgpu / Vulkan). |
| 💾 **İki yönlü kayıtlar** | Orijinalin kayıtları Abyssal'da açılır, tersi de geçerlidir. |
| 🌐 **Çok oyunculu** | Orijinalin ağ protokolünü konuşur, bu yüzden orijinal istemcilerle oynayabilir. |
| 🧩 **Modlar** | İçerik paketleri, LuaCs için Lua ve C# modları ve Abyssal'ın kendi Rust modları. |
| 🌍 **Tüm diller** | Orijinalin desteklediği 13 dil. |

## 🚧 Durum

Abyssal **geliştirilme aşamasındadır** ve Linux, Windows, macOS ve FreeBSD paketleri [sürümler sayfasındadır](https://github.com/Kolya62/abyssal/releases). Oyunun büyük bölümü hazır, ancak çoğu uzun süre oynanarak değil, yalnızca testlerle ve kısa çalıştırmalarla denetlendi.

**Çalışanlar**

- Baştan sona tek oyunculu sefer modu: bölümler, görevler, karakollar, mürettebat ve düşman yapay zekâsı, yetenekler ve iki yönlü kayıtlar.
- Kurulumunuzda varsa Home & Harbor DLC'si. Henüz kimse sonuna kadar oynamadı.
- Aynı oyun sürümündeki orijinal istemci ve sunucularla çok oyunculu: sandbox, görevler ve sefer. Oyunun içinden oda kurabilir, başlatıcıda sunucu başlatabilir ya da onu penceresiz çalıştırabilirsiniz.
- Modlar: içerik paketleri, LuaCs için Lua ve C# modları ve Abyssal'ın kendi Rust modları. Denenenler arasında Real Sonar ve Neurotrauma var.
- Denizaltı düzenleyicisi ve orijinalinden daha basit bir karakter düzenleyicisi; oyun kopyanızda sisteminiz için Steam kitaplığı varsa Atölye'nin popüler modları.
- Sisteminiz için bir Steam kitaplığı varsa tek oyunculu modda ve sunucularda Steam başarımları. Biri gerçek bir hesapla kazanıldı, diğerleri yalnızca testlerle denendi. Ayarlardan kapatılabilirler.

**Eksikler**

- Karakter düzenleyicisinde sıfırdan karakter oluşturma ve animasyonları fareyle ayarlama. Atölye'de yayımlama.
- Bazı modlar: Soundproof Walls 2.0 çalışmıyor, Enhanced Immersion ise yalnızca kısmen çalışıyor.
- macOS, FreeBSD ve ARM64 paketleri derleniyor, ancak henüz kimse denemedi.

Kod içeren modlar, siz başlatıcıda açana kadar kapalıdır. Bir C# modu bilgisayarınızda sizin yapabildiğiniz her şeyi yapabilir, bu yüzden yalnızca yazarlarına güvendiklerinizi açın.

Ayrıntılı durum [`HANDOFF.md`](../../HANDOFF.md) dosyasında, tasarım ise [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md) dosyasındadır.

## 🛠️ Derleme ve çalıştırma

**Gerekenler:** kararlı [Rust](https://rustup.rs) 1.100.1+ araç zinciri, Vulkan destekli bir ekran kartı, Linux veya Windows ve kendi Barotrauma kurulumunuz.

Linux'ta derleme için bir C derleyicisi ile ALSA ve zlib başlık dosyaları gerekir (Debian ve Ubuntu: `sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`), Windows'ta ise Visual Studio'nun C++ araçları.

```bash
cargo build --release
```

```bash
# Başlatıcı (oyunu Steam kütüphanenizde bulur ya da ABYSSAL_GAME_DIR ayarlayın)
./target/release/abyssal

# Başlatıcı olmadan oyun
./target/release/abyssal play

# Bir denizaltıyı test modunda, reaktör çalışırken açın
./target/release/abyssal play --sub Humpback --reactor-on

# Kurulumunuzu ve tüm içerik paketlerini denetleyin
./target/release/abyssal check-install

# Penceresiz sunucu
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

Oyun klasörünü göstermek için `--game-dir <DIR>` veya `ABYSSAL_GAME_DIR` ortam değişkenini kullanın.

Oyunun Windows sürümünde Linux için Steam kitaplığı yoktur. Linux'ta bu sürümle Steam kullanmak için oyunun Linux sürümündeki `libsteam_api64.so` dosyasını `~/.local/share/abyssal/steam` klasörüne koyun.

C# modları ayrıca .NET 8 çalışma zamanını ve Abyssal'ın bunlar için hazırladığı derlemeleri gerektirir. Bu komut onları derler ve .NET 8 SDK ister:

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 Katkıda bulunma

Katkılarınızı bekliyoruz. Lütfen [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (gereksinimler, çalışma şekli, denetimler, hata bildirimi) ve [`AGENTS.md`](../../AGENTS.md) (orijinalle çalışmanın hukuki kuralları dahil tüm kurallar) dosyalarını okuyun. Hata bildirimleri yeniden üretme adımlarını içermelidir.

## ⚖️ Sorumluluk reddi

Abyssal resmî olmayan bir hayran projesidir. FakeFish, Undertow Games veya Daedalic Entertainment tarafından yapılmamış, onaylanmamış ve desteklenmemektedir. Barotrauma, ilgili sahiplerinin ticari markasıdır. Orijinal oyunun tüm içeriği sahiplerine aittir ve yalnızca kullanıcının kendi kurulumundan kullanılır.

## 📄 Lisans

Abyssal özgür yazılımdır: Free Software Foundation tarafından yayımlanan GNU Genel Kamu Lisansı'nın 3. sürümü veya (tercihinize göre) daha sonraki herhangi bir sürümü koşullarında yeniden dağıtabilir ve/veya değiştirebilirsiniz. Bkz. `COPYING` (metin: https://www.gnu.org/licenses/gpl-3.0.txt). Hukuken geçerli olan lisansın İngilizce metnidir.

Ek bir izin olarak Abyssal, Steamworks SDK ile birleştirilebilir (bkz. [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Yazarlar

Bkz. [`AUTHORS.md`](../../AUTHORS.md).
