# Güvenlik

## Korunanlar

| Tehdit | Önlem |
|---|---|
| Ağı dinlemek | Yalnızca TLS 1.3; şifresiz mod yok |
| Başka cihaz kılığına girmek | Eşleşilen sertifikanın parmak izi sabitlenir |
| Eşleşme sırasında araya girmek | İki ekranda karşılaştırılan kod; taahhütlü nonce değişimi |
| Tanımadığınız cihazın dosya göndermesi | Reddedilir; hızlı kaydet'i açmadıkça (varsayılan: kapalı) eşleşmiş cihazda bile her aktarım onay ister |
| Klasör dışına dosya yazmak | Ad denetimi, sembolik bağ reddi |
| Dosyanın bozulması | Her dosya için SHA-256; uyuşmazsa kaydedilmez |
| Kötü dosya adıyla arayüzde kod çalıştırmak | Yalnızca `textContent`, katı CSP |
| Eşleşme isteği yağmuru | Aynı anda tek istek, redden sonra 10 sn bekleme |

## Sınırlar (bilerek açık yazılmıştır)

- **Bağımsız bir güvenlik denetiminden geçmedi.** Testler beklenen saldırıları dener, açık
  olmadığını kanıtlamaz.
- Güvenlik, eşleşirken kodları gerçekten karşılaştırmanıza bağlıdır.
- Aynı ağdaki herkes cihaz adınızı ve parmak izinizi görebilir ("Ağda görünür" kapatılabilir).
- Aynı ağdaki bir saldırgan aktarımı veya cihaz bulmayı engelleyebilir (içeriği okuyamaz).
- Özel anahtar diskte şifresiz durur; bilgisayar hesabınıza erişen onu alabilir.
- Gelen dosyalar virüs taramasından geçirilmez; Windows'ta "internetten indirildi" işareti
  eklenmez.
- Kurulum dosyaları dijital olarak imzalı değildir.
- Kuantum sonrası anahtar değişimi kullanılmaz.
