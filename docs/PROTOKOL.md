# Protokol (sürüm 1)

## Cihaz bulma
UDP 53530; çoklu yayın `239.255.53.53` ve alt ağ yayını, 2 saniyede bir
`{"app":"aktar1","name","port","fingerprint"}`. Doğrulanmaz, yalnızca adres ipucudur.

## Bağlantı
TCP (varsayılan 53530) üzerinde TLS 1.3, iki taraflı kendinden imzalı sertifika.
Kimlik = SHA-256(sertifika). Mesaj = 4 bayt uzunluk + JSON.

## Eşleştirme
1. İ→Y `Hello{intent: Pair}`, `PairCommit{H("aktar-commit-v1" ‖ ni)}`
2. Y→İ `PairNonce{ny}`
3. İ→Y `PairReveal{ni}` (Y taahhüdü doğrular)
4. Kod = H("aktar-sas-v1" ‖ TLS exporter ‖ fpİ ‖ fpY ‖ ni ‖ ny) mod 10⁶
5. İki taraf `PairConfirm`; ikisi de onaylarsa parmak izleri kaydedilir.

## Aktarım
`Hello{Send}` → `Ready` → `Offer{dosyalar}` → `Accept`/`Reject`, sonra her dosya için:
ham baytlar → `FileEnd{sha256}` → `FileAck`.
Sınırlar: aktarım başına 10.000 dosya, klasör derinliği 32.
