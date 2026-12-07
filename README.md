# Aktar

Aynı Wi-Fi/yerel ağdaki cihazlar arasında dosya ve klasörleri **orijinal haliyle**
(sıkıştırmadan, yeniden kodlamadan) doğrudan aktarır. İnternet, sunucu ya da hesap yoktur.

## Durum

| Platform | Durum |
|---|---|
| Linux | Derlendi; arayüzden eşleştirme, gönderme ve alma denendi |
| Windows | Derlendi; **gerçek Windows'ta henüz denenmedi** |
| macOS | GitHub derlemesi hazır, henüz çalıştırılmadı |
| Android | Sıradaki aşama (henüz APK yok) |
| iOS | Sonraya bırakıldı |

## Kurulum

Hazır kurulum dosyaları bu deponun **Releases** sayfasındadır. `SHA256SUMS.txt` ile
indirdiğiniz dosyayı doğrulayabilirsiniz.

**Windows:** `Aktar_0.1.0_x64-setup.exe` dosyasını çalıştırın. Program imzalı olmadığı için
Windows uyarırsa "Ek bilgi → Yine de çalıştır" deyin. İlk açılışta güvenlik duvarı sorarsa
**özel ağlar** için izin verin (Wi-Fi'ınız Windows'ta "Özel ağ" olmalı).

**Linux (Ubuntu 24.04+ / Debian 13+):** `sudo apt install ./Aktar_0.1.0_amd64.deb`
Güvenlik duvarı açıksa `53530/tcp` ve `53530/udp` portlarına yerel ağdan izin verin.

## Kullanım

1. İki cihazda da Aktar'ı açın.
2. Birinde diğerinin yanındaki **Eşleştir**'e basın. İki ekranda **aynı 6 haneli kod**
   görünüyorsa ikisinde de onaylayın. Bu işlem cihaz başına bir kez yapılır.
3. Dosyaları ekleyin (veya sürükleyin), **Gönder**'e basın, karşı tarafta **Kabul et** deyin.

Gelen dosyalar `İndirilenler/Aktar` klasörüne kaydedilir; var olan dosyanın üzerine yazılmaz.
Cihaz görünmüyorsa "Cihaz görünmüyor mu?" altından IP adresiyle eşleştirin.

## Geliştirme

```
cargo test                 # çekirdek ve güvenlik testleri
cd app && npm ci
npm run tauri build        # bulunduğunuz sistem için kurulum paketi
```

- `crates/core` — protokol, şifreleme, aktarım
- `crates/cli` — komut satırı sürümü (`aktar al`, `aktar esles`, `aktar gonder`)
- `app` — masaüstü arayüzü (Tauri 2)

GitHub'a yüklendiğinde `.github/workflows/derle.yml` Windows, Linux ve macOS paketlerini
otomatik derler; **Actions** sekmesinden indirilir.

Ayrıntılar: [docs/GUVENLIK.md](docs/GUVENLIK.md), [docs/PROTOKOL.md](docs/PROTOKOL.md)

## Lisans

[MIT](LICENSE) © 2026 gserim. Serbestçe kullanabilir, değiştirebilir ve dağıtabilirsiniz;
telif ve lisans bildirimini korumanız gerekir.
