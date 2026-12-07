Test release. **It has not had an independent security audit.**

**New in 0.3.0: security**
- New devices can pair only after you press "Let a new device pair with this one".
- When pairing, you pick the code shown on the other screen out of three.
- Your device name is announced only while pairing is open.
- Programs are warned about; quick save never accepts them.
- Received files are marked as downloaded (Windows, macOS); received folders are always new.
- Protection against forged addresses and connection floods; a vulnerable library updated.
- Builds are checked for known vulnerabilities and carry a signed build record.

| System | File |
|---|---|
| Windows | `PairSend_0.3.0_x64-setup.exe` |
| Linux | `PairSend_0.3.0_amd64.deb` or `.AppImage` |
| Android 7+ | `PairSend_0.3.0_android.apk` (remove the old version first, then pair again) |
| macOS (Apple silicon) | `.dmg` |

Update **both** devices. The programs are not signed by a recognised publisher, so Windows,
macOS and Android will warn you during installation. Check downloads against `SHA256SUMS.txt`.

---

Deneme sürümü. **Bağımsız bir güvenlik denetiminden geçmedi.**

**0.3.0'daki yenilikler: güvenlik**
- Yeni cihaz yalnızca "Yeni cihazın eşleşmesine izin ver"e bastıktan sonra eşleşebilir.
- Eşleşirken diğer ekrandaki kodu üç seçenek arasından seçersiniz.
- Cihaz adınız yalnızca eşleştirme açıkken ağda duyurulur.
- Programlar için uyarı verilir; hızlı kaydet bunları asla kabul etmez.
- Gelen dosyalar "indirildi" olarak işaretlenir (Windows, macOS); gelen klasör her zaman yenidir.
- Sahte adres ve bağlantı yağmuruna karşı koruma; açığı olan bir kütüphane güncellendi.
- Derlemeler bilinen açıklara karşı taranır ve imzalı derleme kaydı taşır.

**İki cihazı da** güncelleyin. Android'de önce eski sürümü kaldırıp cihazları yeniden eşleştirin.
Programlar tanınmış bir yayıncı imzası taşımadığı için Windows, macOS ve Android kurulumda uyarır.
