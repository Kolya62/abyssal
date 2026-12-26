# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (tr).

# review
menu-version = Abyssal { $version } (oyun { $game })
# review
menu-disclaimer = Abyssal, oyun motorunun resmi olmayan bir yeniden uygulamasıdır. Orijinal oyunun kendi kopyanızı gerektirir.
# review
menu-not-implemented = Henüz uygulanmadı
# review
settings-remote-content = Oyunun web sitesinden haberleri yükle
# review
settings-remote-content-tooltip = Ana menüde haber sütununu gösterir ve oyunun web sitesindeki istenmeyen sunucu listesini kullanır. Varsayılan olarak kapalıdır: Abyssal izniniz olmadan hiçbir sunucuya bağlanmaz.
# review
settings-use-steam = Steam'i kullan
# review
settings-use-steam-tooltip = Başarımlar, herkese açık sunucular, arkadaşlar ve diğer oyuncuların sunucuları için gereklidir. Steam çalıştığı sürece oynadığınızı gösterir ve süreyi sayar. Kapalıysa Abyssal Steam'i hiç yüklemez ve sunuculara adresle katılırsınız.
# review
settings-achievements = Steam başarımları
# review
settings-achievements-tooltip = Abyssal, başarımlarınızı ve katettiğiniz kilometre gibi sayıları Steam'e bildirir. Bunun için Steam oyunla birlikte başlar. Kapalıysa Steam'e hiçbir şey bildirilmez ve Steam yalnızca çok oyunculu ekranları açtığınızda başlar. Hile kullandıktan sonra, oyunu yeniden başlatana kadar başarım kazanılmaz.
# review
steam-off-by-setting = Steam ayarlarda kapalı: herkese açık sunucular ve arkadaşlar yok. Adresle katılabilirsiniz.
# review
steam-off-no-library = Bu oyun kopyasında bu sistem için Steam kitaplığı yok: herkese açık sunucular ve arkadaşlar yok. Adresle katılabilirsiniz.
# review
steam-off-failed = Steam başlatılamadı: herkese açık sunucular ve arkadaşlar yok. Adresle katılabilirsiniz.
# review
steam-off-logged-off = Steam'de oturum açmadınız: herkese açık sunucular ve arkadaşlar yok. Adresle katılabilirsiniz.
# review
settings-recommended = { $name } (önerilir)
# review
settings-texture-compression-tooltip = Dokular ekran kartı belleğinin yaklaşık dörtte birini kaplar; gözle görülür bir fark olmaz. Sıkıştırılmış kopyalar arka planda hazırlanır, bu yüzden kazanç bir sonraki açılışta görülür.

# review
support-title = Yazarı destekle (USDT)
# review
support-copy = Adresi kopyalamak için tıklayın
# review
support-warning = Yalnızca USDT gönderin ve yalnızca adresin yanında gösterilen ağı kullanın. Diğer coinler veya ağlar kaybolur.

# review
mods-folder-readonly = Abyssal oyun klasörünü değiştirmez. Bunu orijinal oyunda veya dosya yöneticinizde yapın.
# review
mods-code-not-supported = Bu mod C# kodu içeriyor. Abyssal bunu henüz çalıştırmıyor: yalnızca içerik dosyaları yüklenir.
# review
mods-code-off = Bu mod çalışmayan Lua betikleri içeriyor. Başlatıcıda Modlar bölümünden açılabilirler.
# review
mods-code-on = Bu modun Lua betikleri çalışıyor.

# review
view-biome-unknown = Bilinmeyen biyom "{ $biome }". Geçerli seviye oluşturma tanımlayıcıları: { $valid }

# review
circuitbox-filter = Filtre

# review
pause-menu-quit-game = Oyundan çık
# review
pause-menu-quit-game-verification = Oyundan çıkılsın mı? Kaydedilmemiş ilerleme kaybolacak.
# review
round-start-failed =
    Tur başlatılamadı:
    { $error }

    Kayıtların değiştirilmedi.

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
# review
npc-service-map = Sefer haritası henüz Abyssal'da uygulanmadı.

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

# review
gfx-anti-aliasing = Kenar yumuşatma
# review
gfx-anti-aliasing-tooltip = Duvarların, dönmüş nesnelerin ve gölgelerin tırtıklı kenarlarını yumuşatır. Yazılar ve arayüz keskin kalır. Orijinal oyunda yoktur.
# review
gfx-anti-aliasing-off = Kapalı
# review
gfx-anti-aliasing-fxaa = FXAA (hızlı)
# review
gfx-anti-aliasing-smaa = SMAA (daha iyi)
# review
gfx-world-resolution = Dünya çözünürlüğü
# review
gfx-world-resolution-tooltip = Dünyayı pencereden büyük çizip küçültür: en temiz görüntü, ama ekran kartına dört kata kadar fazla iş. Orijinal oyunda yoktur.
# review
gfx-world-resolution-window = Pencere gibi
# review
gfx-mipmaps = Mipmap'ler
# review
gfx-mipmaps-tooltip = Kamera uzaktayken küçük ayrıntıların titremesini azaltır. Üçte bir daha fazla ekran belleği kullanır. Orijinal oyunda yoktur.

# review
server-start-failed = Sunucu başlatılamadı: { $error }

# review
net-mods-code-note = Modlardaki kod (C#, Lua, WebAssembly) yüklenmez ve çalıştırılmaz.
# review
net-mods-code-found = Bu modlar çalıştırılmayacak kod içeriyor, bu yüzden oyununuz sunucununkinden farklı olabilir: { $mods }
# review
net-mods-other-game = Sunucunun oyun dosyaları sizinkilerle aynı değil. İki tarafta da aynı oyun sürümü gerekir.
# review
net-mods-failed = "{ $mod }" modu indirilemedi. { $reason }
# review
net-mods-error-disk = Dosyaları okunamadı veya yazılamadı.
# review
net-mods-error-large = Çok büyük.
# review
net-mods-error-broken = Sunucunun gönderdiği dosya bozuk veya izin verilmeyen türde.
# review
net-mods-error-manifest = Yüklenemiyor.
# review
net-mods-error-plugin = Bir sunucunun göndermemesi gereken bir eklenti içeriyor.
# review
net-mods-error-hash = Sunucunun gönderdiği mod, kullandığı mod değil.
# review
net-mods-content-failed = Oyun, sunucunun modlarıyla yüklenemedi: { $reason }

# review
server-settings-without-effect = * Abyssal sunucularında henüz etkisi yok.

# The Workshop in the Mods tab.
# review
workshop-needs-steam = Popüler modların listesi Steam'den gelir. Görmek için Steam'i başlatıp giriş yapın.
# review
workshop-nothing-found = Bu sözcüklere uyan mod yok.
