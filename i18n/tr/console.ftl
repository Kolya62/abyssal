# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (tr): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

# review
console-no-tokens = "{ $line }" içinde çalıştırılacak bir şey yok.
# review
console-unknown-command = Bilinmeyen komut "{ $name }". Liste için help yazın.
# review
console-help-unknown = "{ $name }" adında bir komut yok.
# review
console-cheat-required = "{ $command }" bir hile komutu. Önce enablecheats ile hileleri açın.
# review
console-cheat-achievements = Hileleri açmak, oyun yeniden başlatılana kadar başarımları kapatır.
# review
console-cheats-enabled = Hile komutları açık.
# review
console-achievements-off = Başarımlar bu oturumun sonuna kadar kapalı.
# review
console-not-permitted = "{ $name }" komutunu kullanma izniniz yok.
# review
console-sent-to-server = Sunucuya gönderildi: { $line }
# review
console-warning = Uyarı: { $text }
# review
console-inner-exception = Nedeni: { $text }
# review
console-no-matching-character = Eşleşen karakter yok.
# review
console-several-characters = Birden fazla karakter eşleşiyor. Seçmek için 0 ile { $max } arasında bir dizin ekleyin.
# review
console-character-index-range = Dizin aralık dışında. 0 ile { $max } arasını kullanın.
# review
console-character-you = { $name } (siz)
# review
console-no-controlled-character = Bir karakteri kontrol etmiyorsunuz.
# review
console-give-no-item = Verilecek eşyayı belirtin.
# review
console-item-not-found = "{ $item }" adında bir eşya yok.
# review
console-item-did-you-mean = Belki "{ $name }"?
# review
console-item-quote-hint = Boşluk içeren adları tırnak içine alın: spawnitem "{ $name }"
# review
console-item-spawn-failed = Eşya oluşturulamadı (argümanlar: { $args }).
# review
console-spawn-bad-team = "{ $value }" bir takım değil.
# review
console-spawn-bad-crew-flag = "{ $value }", "mürettebata ekle" olarak okunamadı; { $default } kullanılıyor.
# review
console-teleport-not-in-round = Işınlanma yalnızca bir tur sırasında çalışır.
# review
console-teleport-unknown-location = Bilinmeyen ışınlanma konumu "{ $location }".
# review
console-teleport-no-character = Işınlanacak kimse yok; argümanları kontrol edin.
# review
console-godmode-on = { $name } için tanrı modu açık
# review
console-godmode-off = { $name } için tanrı modu kapalı
# review
console-affliction-no-strength = Rahatsızlık için bir güç belirtin.
# review
console-affliction-unknown = Bilinmeyen rahatsızlık "{ $name }".
# review
console-affliction-bad-strength = "{ $value }" geçerli bir güç değil.
# review
console-healed = { $name }: hasar ve yaygın rahatsızlıklar giderildi
# review
console-healed-all = { $name }: tüm rahatsızlıklar giderildi
# review
console-killed = { $name }: öldürüldü
# review
console-freecam-on = Serbest kamera açık
# review
console-freecam-off = Serbest kamera kapalı
# review
console-freecam-lost-character = Önceki karaktere dönülemiyor: ölü ya da yok.
# review
console-pause-state = { $paused ->
    [true] Oyun duraklatıldı
   *[false] Oyun devam ediyor
}
# review
console-pause-multiplayer = Çok oyunculu modda oyun duraklatılamaz.
# review
console-toggle = { $feature }: { $on ->
    [true] açık
   *[false] kapalı
}
# review
console-bind-missing = Bir tuş ve bir komut belirtin.
# review
console-bind-bad-key = "{ $key }" bir tuş ya da fare düğmesi değil.
# review
console-bind-done = { $key } artık "{ $command }" komutunu çalıştırıyor.
# review
console-bind-duplicate = { $key } zaten "{ $existing }" komutunu çalıştırıyor; basınca ikisi de çalışır.
# review
console-unbind-missing = Serbest bırakılacak tuşu belirtin.
# review
console-unbind-done = Tuş ataması kaldırıldı.
# review
console-savebinds-question = Tuş atamalarını kaydetmek oyunun kontrolünü zorlaştırabilir. { $count } atama kaydedilsin mi? Y/N
# review
console-savebinds-aborted = Tuş atamaları kaydedilmedi.
# review
console-prefab-entry = - { $name } ({ $tags }), bağlantılar: { $links }
# review
console-savebinds-done = Tuş atamaları kaydedildi.
# review
console-savebinds-failed = Tuş atamaları kaydedilemedi: { $error }
# review
console-dump-failed = { $path } yazılamadı: { $error }
# review
console-log-folder-failed = Konsol günlüğü klasörü { $path } oluşturulamadı: { $error }
# review
console-log-write-failed = Konsol günlüğü { $path } yazılamadı: { $error }
# review
console-not-available = "{ $command }" henüz Abyssal'da yok.
# review
console-needs-round = "{ $command }" yalnızca bir tur sırasında çalışır.
# review
console-no-tasks = Arka planda çalışan görev yok.
# review
console-no-debug-overlay = Abyssal bu hata ayıklama görünümünü henüz çizmiyor.
# review
console-objective-usage = Kullanım: objective add|complete|fail|remove <id> [üst id]
# review
console-no-main-menu = Denizaltı görünümünün dönülecek bir ana menüsü yok.
# review
console-kit-missing = Bir set belirtin: k, m, y, u, f9, f10 veya f11.
# review
console-spawn-failed = "{ $name }" oluşturulamadı: { $error }
# review
console-spawn-at-cursor = Henüz doğma noktası yok: imlecin yanında oluşturuldu.
# review
console-clipboard-failed = Pano kullanılamadı: { $error }
# review
console-overlay-fps = FPS: { $fps }
# review
console-overlay-physics = Fizik: { $rate }
# review
console-debug-wall-damage = Hasar: %{ $percent }
# review
console-overlay-frame = Kare: { $avg } ms (en fazla { $max } ms)
# review
console-feature-los = Görüş hattı
# review
console-feature-lighting = Aydınlatma
# review
console-feature-debugdraw = Hata ayıklama çizimi
# review
console-feature-debugdrawlos = Görüş hattı hata ayıklama çizimi
# review
console-feature-debugwiring = Kablolama hata ayıklama modu
# review
console-feature-devmode = Geliştirici modu
# review
console-feature-debugdrawlocalization = Metin anahtarı hata ayıklama çizimi
# review
console-feature-fpscounter = FPS sayacı
# review
console-feature-showperf = Performans istatistikleri
# review
console-feature-hudlayoutdebugdraw = HUD yerleşimi hata ayıklama çizimi
# review
console-feature-interactdebugdraw = Etkileşim hata ayıklama çizimi
# review
console-feature-hud = HUD
# review
console-feature-editwater = Su düzenleme
# review
console-feature-editfire = Ateş yerleştirme
# review
console-feature-verboselogging = Ayrıntılı günlük
# review
console-feature-godmode-mainsub = Ana denizaltı tanrı modu
# review
console-crewai-enabled = Mürettebat yapay zekâsı açık
# review
console-crewai-disabled = Mürettebat yapay zekâsı kapalı
# review
console-enemyai-enabled = Canavar yapay zekâsı açık
# review
console-enemyai-disabled = Canavar yapay zekâsı kapalı
# review
console-monster-restrictions = Canavar hedefleme kısıtlamaları: { $set }
# review
console-monster-restrictions-bad = "{ $value }" bir hedefleme kısıtlaması değil (None, PlayerCharacters, PlayerSubmarines değerlerini virgülle ayırarak kullanın).

# Video playback (docs/specs/video-playback.md §11.2).
# review
video-open-failed = { $path } videosu oynatılamadı: { $reason }
# review
video-intro-failed = { $path } giriş videosu oynatılamadı; giriş videoları bu oturum için kapatıldı.
# review
video-dlc-ending-failed = Home & Harbor bitiş videosu { $path } yüklenemedi.
# review
video-not-found = Şu konumda video bulunamadı: { $path }
# review
video-decode-error = { $path } videosu: { $frame }. kare çözülemedi; sonraki anahtar kare bekleniyor.
# review
video-reason-not-found = dosya bulunamadı
# review
video-reason-container = WebM/Matroska dosyası değil
# review
video-reason-no-video = video izi yok
# review
video-reason-codec = desteklenmeyen video kodeği { $codec }
# review
video-reason-file-too-large = dosya çok büyük
# review
video-reason-picture-too-large = görüntü çok büyük

# Ballast flora (docs/specs/ballast-flora.md §3.4).
# review
console-ballastflora-infected = { $pump } pompası { $hull } bölmesinde { $prefab } ile enfekte edildi.
# review
console-ballastflora-no-pump = Enfekte edilecek, balast florası olmayan balast pompası yok.
# review
console-ballastflora-unknown = "{ $name }" adında bir balast florası yok.
# review
console-ballastflora-growthwarp = Balast florası büyüme hızlandırması: sonraki { $amount } dal ardışık tiklerde büyür.
# review
console-ballastflora-usage = Kullanım: ballastflora infect [tanımlayıcı] | ballastflora growthwarp [miktar]

# Talents and experience (docs/specs/talents/06-ui.md §7).
# review
console-talent-unknown = "{ $name }" yeteneği bulunamadı.
# review
console-talent-given = { $name } artık "{ $talent }" yeteneğine sahip.
# review
console-talent-job-unknown = "{ $name }" mesleği bulunamadı.
# review
console-talent-no-tree = "{ $name }" mesleğinin yeteneği yok.
# review
console-experience-missing = Bir deneyim miktarı girin.
# review
console-experience-no-info = Bu karakter deneyim kazanamaz.
# review
console-experience-bad = "{ $value }" bir tam sayı değil.
# review
console-experience-given = { $name }: { $amount } deneyim eklendi
# review
console-garden-number = Bir sayı girin.
# review
console-garden-delay = Bitkiler her { $value } saniyede bir büyümeye çalışır.
# review
console-garden-speed = Bitkiler { $value } kat hızlı büyür.
# review
console-garden-health = { $count } bitkinin sağlığı %{ $value } olarak ayarlandı.
# review
console-tainted-no-gene = İmlecin altında genetik materyal yok.
# review
console-tainted-on = Genetik materyal artık bozuk.
# review
console-tainted-off = Genetik materyal artık temiz.
# review
console-campaign-teleport-on = Sefer haritasında ışınlanma açık. Bir konuma gitmek için çift tıklayın; Alt basılıyken hemen yüklenir.
# review
console-campaign-teleport-off = Sefer haritasında ışınlanma kapalı.
# review
console-no-campaign = Sefer yok.
# review
console-server-command = Sunucu komutu: { $line }
