# PairSend

[English](README.md) · **Türkçe**

Aynı Wi-Fi/yerel ağdaki cihazlar arasında dosya ve klasörleri **orijinal haliyle**
(sıkıştırmadan, yeniden kodlamadan) doğrudan aktarır. İnternet, sunucu ya da hesap yoktur.

Her aktarım şifrelidir ve size yalnızca 6 haneli kodla eşleştiğiniz cihazlar dosya
gönderebilir.

## Durum

| Platform | Durum |
|---|---|
| Linux | Derlendi; arayüzden eşleştirme, gönderme ve alma denendi |
| Windows | GitHub'da derleniyor; ilk denemeler sürüyor |
| macOS | Derleme ayarı hazır, henüz çalıştırılmadı |
| Android 7+ | APK GitHub'da derleniyor; ilk denemeler sürüyor |
| iOS | Sonraya bırakıldı |

Arayüz Türkçe ve İngilizcedir.

## Kurulum

Kurulum dosyaları bu deponun **Releases** sayfasında yayımlanır; `SHA256SUMS.txt` ile
doğrulayın.

**Windows:** `PairSend_0.3.0_x64-setup.exe` dosyasını çalıştırın. Program imzalı olmadığı için
Windows uyarırsa "Ek bilgi → Yine de çalıştır" deyin. İlk açılışta güvenlik duvarı sorarsa
**özel ağlar** için izin verin (Wi-Fi'ınız Windows'ta "Özel ağ" olmalı).

**Android:** `PairSend_0.3.0_android.apk` dosyasını telefona indirip açın, o kaynaktan kuruluma izin
verin. Android 17 ve üzerinde sorulan yerel ağ iznini verin. Aktarım sırasında uygulama açık kalsın. Deneme sürümleri tek kullanımlık anahtarla imzalanır:
yenisini kurmadan önce eskisini kaldırın.

**Linux (Ubuntu 22.04+):** `sudo apt install ./PairSend_0.3.0_amd64.deb`
Güvenlik duvarı açıksa `53530/tcp` ve `53530/udp` portlarına yerel ağdan izin verin.

## Kullanım

1. İki cihazda da PairSend'i açın.
2. Birinci cihazda **Yeni cihazın eşleşmesine izin ver**'e basın. İkinci cihazda onun yanındaki
   **Eşleştir**'e basın: 6 haneli bir kod görünür. Bu kodu birinci cihazda seçin, sonra ikincide
   onaylayın. Bu işlem cihaz başına bir kez yapılır.
3. Dosyaları ekleyin (veya sürükleyin), **Gönder**'e basın, karşı tarafta **Kabul et** deyin.

Gelen dosyalar doğrudan `İndirilenler` (Android'de `Download`) klasörüne kaydedilir; var
olan dosyanın üzerine yazılmaz, gelen klasör her zaman yeni oluşturulur. Android'de gönderirken yalnızca dosya seçilebilir, klasör seçilemez.
Cihaz görünmüyorsa "Cihaz görünmüyor mu?" altından IP adresiyle eşleştirin.

## Ekranlar

- **Geçmiş:** resim önizlemeli gelen dosya listesi; açma, klasörde gösterme, listeden kaldırma.
  Android'de dosyalar telefonun Dosyalar uygulamasından açılır.
- **Bilgi:** bu cihazın adı, IP adresi, portu ve kimliği.
- **Ayarlar:** tema, renk, dil, animasyonlar; her zaman üstte, sistem tepsisi ve oturum açılışında
  başlatma (bilgisayarlar); hızlı kaydet, kayıt klasörü, otomatik bitir, geçmiş; sunucu,
  görünürlük, cihaz adı ve port.

Her aktarım onay ister. **Hızlı kaydet** (varsayılan olarak kapalı) bu soruyu resim, video,
belge ve arşivler için kaldırır; tüm eşleşmiş cihazlarda ya da yalnızca ★ ile
işaretlediklerinizde. Programlar ve diğer dosyalar her zaman sorulur.

**Ortak Wi-Fi'da** (kafe, otel, okul): orada eşleştirmeyi açmayın; aktarım yapmıyorsanız
Ayarlar → Ağ altından **Durdur**'a basın.

## Derleme

```
cargo test                 # çekirdek ve güvenlik testleri
cd app && npm ci
npm run tauri build        # bulunduğunuz sistem için kurulum paketi
```

- `crates/core` — protokol, şifreleme, aktarım
- `crates/cli` — komut satırı sürümü (`pairsend receive`, `pairsend pair`, `pairsend send`)
- `app` — masaüstü arayüzü (Tauri 2)

Ayrıntılar: [güvenlik](docs/GUVENLIK.md), [protokol (İngilizce)](docs/PROTOCOL.md)

PairSend **bağımsız bir güvenlik denetiminden geçmedi**.

## Lisans

[MIT](LICENSE) © 2026 gserim. Serbestçe kullanabilir, değiştirebilir ve dağıtabilirsiniz;
telif ve lisans bildirimini korumanız gerekir.
