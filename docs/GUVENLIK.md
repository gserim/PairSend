# Güvenlik

PairSend **ağın güvensiz olduğunu** varsayar: aynı Wi-Fi'daki herkes ağı dinleyebilir, sahte
paket gönderebilir ve cihazınıza bağlantı açmayı deneyebilir.

## Korunanlar

| Tehdit | Önlem |
|---|---|
| Ağı dinlemek | Yalnızca TLS 1.3; şifresiz mod yok |
| Eşleşmiş cihaz kılığına girmek | Eşleşilen sertifikanın parmak izi sabitlenir |
| Eşleşme sırasında araya girmek | TLS oturumuna bağlı 6 haneli kod; taahhütlü nonce değişimi |
| Koda bakmadan onaylamak | İstek alan cihaz, üç kod arasından doğrusunu seçmek zorunda |
| Yabancıların eşleşme isteği | Siz eşleştirmeyi açmadıkça reddedilir (3 dakika, tek yeni cihaz, 20 başarısız denemede kapanır) |
| Sahte adresin seçilen cihaz yerine yanıt vermesi | Eşleşirken duyurulan parmak izi sabitlenir |
| Kim olduğunuzu ağa yaymak | Cihaz adı yalnızca eşleştirme açıkken duyurulur |
| Tanımadığınız cihazın dosya göndermesi | Reddedilir; hızlı kaydet'i açmadıkça (varsayılan: kapalı) eşleşmiş cihazda bile her aktarım onay ister |
| Dosyaların arasına gizlenen programlar | Bilinen program türleri için uyarı verilir ve en üstte listelenir; hızlı kaydet bunları asla kabul etmez |
| Yanlışlıkla onaylamak | Onay düğmeleri soru bir an göründükten sonra çalışır; Android'de başka uygulamanın penceresinin örttüğü noktaya dokunuş yok sayılır |
| Gelen programın uyarısız çalışması | "İnternetten indirildi" olarak işaretlenir (Windows, macOS) |
| Klasör dışına dosya yazmak | Ad denetimi, sembolik bağ reddi |
| Var olan klasöre dosya sokmak, dosyanın üstüne yazmak | Gelen klasör her zaman yeni oluşturulur; hiçbir dosyanın üzerine yazılmaz |
| Dosyanın bozulması | Her dosya için SHA-256; uyuşmazsa kaydedilmez |
| Kötü dosya adıyla arayüzde kod çalıştırmak | Yalnızca `textContent`, katı CSP |
| Tek makinenin sizi engellemesi ya da rahatsız etmesi | Adres başına sınırlar; eşleşmiş cihaz başına tek bekleyen istek ve art arda redden sonra ara; sahte adresler aynı anda denenir |
| Kaybolan ya da artık güvenmediğiniz cihaz | "Eşleşmeyi kaldır" süren ve bekleyen aktarımlarını da durdurur |
| Kullanılan kütüphanelerdeki bilinen açıklar | Derleme `cargo audit` ve `npm audit` ile taranır; açık varsa sürüm yayımlanmaz |
| Değiştirilmiş kurulum dosyası | SHA-256 özetleri ve imzalı derleme kaydı (aşağıda) |

## İndirilen dosyayı doğrulamak

0.3.0'dan itibaren her dosyanın hangi koddan, hangi derlemeyle üretildiğini gösteren imzalı bir
kayıt vardır. [GitHub CLI](https://cli.github.com) ile:

```
gh attestation verify PairSend_0.3.0_x64-setup.exe --repo gserim/PairSend
```

## Sınırlar (bilerek açık yazılmıştır)

- **Bağımsız bir güvenlik denetiminden geçmedi.** Testler beklenen saldırıları dener, açık
  olmadığını kanıtlamaz.
- Güvenlik, gerçekten karşı ekrandaki kodu seçmenize ve yalnızca kendi cihazlarınızı (ya da
  güvendiğiniz kişileri) eşleştirmenize bağlıdır.
- Aynı ağdaki herkes orada bir PairSend cihazı olduğunu ve değişmeyen parmak izini görebilir
  ("Ağda görünür" kapatılabilir).
- Aynı ağdaki bir saldırgan (örneğin aynı anda birçok makine gibi davranarak) cihaz bulmayı,
  eşleştirmeyi ya da aktarımı yine engelleyebilir; içeriği okuyamaz.
- Program uyarısı dosya adına bakar. Arşivlerin içine bakılmaz: hızlı kaydet, içinde program olan
  bir zip dosyasını kabul eder.
- Eşleştirmeyi başlatan tarafta yalnızca evet/hayır düğmesi vardır. Kodunu diğer cihazda seçmeden
  onaylarsanız araya giren biri o cihazla eşleşebilir.
- Ayarlar'daki "Durdur", uygulama yeniden açılana kadar geçerlidir.
- Özel anahtar diskte şifresiz durur; zararlı yazılım ya da hesabınızı kullanan biri alabilir.
- Gelen dosyalar virüs taramasından geçirilmez. "İndirildi" işareti her dosya sisteminde
  saklanamaz; Linux ve Android'de böyle bir işaret yoktur.
- Kurulum dosyaları tanınmış bir yayıncı imzası taşımaz.
- Kuantum sonrası anahtar değişimi kullanılmaz.
