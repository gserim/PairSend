"use strict";
// Interface texts. The core always reports errors in English; they are translated here.
const STRINGS = {
  en: {
    thisDevice: "This device:",
    visible: "Visible on network",
    language: "Language",
    toSend: "Files to send",
    clear: "Clear",
    drop: "Drag files or folders into this window.",
    dropPhone: "Add the files you want to send.",
    savedTo: "Received files are saved in Download/PairSend",
    addFiles: "Add files",
    addFolder: "Add folder",
    devices: "Devices",
    searching: "Searching… PairSend must be open on the other device, on the same network.",
    notShowing: "Device not showing up?",
    typeAddress: "Type the other device's address. This device's address:",
    pair: "Pair",
    transfers: "Transfers",
    identity: "Identity:",
    openFolder: "Open received files folder",
    decline: "Decline",
    noNetwork: "no network",
    remove: "Remove",
    folder: "folder",
    pairedOnline: "Paired · online",
    pairedManual: "Paired · address added by hand",
    pairedOffline: "Paired · not visible",
    unpaired: "Not paired · ID {id}",
    unpair: "Unpair",
    send: "Send",
    pairTitle: "Pairing",
    offerTitle: "Incoming files",
    pairText: "Pairing with \"{name}\". Approve only if the SAME code appears on the other screen. If the codes differ, decline.",
    offerText: "\"{from}\" is sending {count} file(s), {total}.",
    more: "… and {n} more file(s)",
    codesMatch: "Codes match",
    accept: "Accept",
    incoming: "↓ Receiving",
    outgoing: "↑ Sending",
    waiting: "Waiting…",
    waitingAccept: "Waiting for the other device to accept…",
    cancel: "Cancel",
    pairFailed: "Pairing failed: {error}",
    pairedWith: "Paired with \"{name}\"",
    failed: "Failed: {error}",
    done: "Complete · {files} file(s) verified",
  },
  tr: {
    thisDevice: "Bu cihaz:",
    visible: "Ağda görünür",
    language: "Dil",
    toSend: "Gönderilecekler",
    clear: "Temizle",
    drop: "Dosya veya klasörleri pencereye sürükleyin.",
    dropPhone: "Göndermek istediğiniz dosyaları ekleyin.",
    savedTo: "Gelen dosyalar Download/PairSend klasörüne kaydedilir",
    addFiles: "Dosya ekle",
    addFolder: "Klasör ekle",
    devices: "Cihazlar",
    searching: "Aranıyor… Diğer cihazda PairSend açık ve aynı ağda olmalı.",
    notShowing: "Cihaz görünmüyor mu?",
    typeAddress: "Diğer cihazın adresini yazın. Bu cihazın adresi:",
    pair: "Eşleştir",
    transfers: "Aktarımlar",
    identity: "Kimlik:",
    openFolder: "Gelen dosyalar klasörünü aç",
    decline: "Reddet",
    noNetwork: "ağ yok",
    remove: "Çıkar",
    folder: "klasör",
    pairedOnline: "Eşleşmiş · çevrimiçi",
    pairedManual: "Eşleşmiş · elle eklenen adres",
    pairedOffline: "Eşleşmiş · görünmüyor",
    unpaired: "Eşleşmemiş · kimlik {id}",
    unpair: "Eşleşmeyi kaldır",
    send: "Gönder",
    pairTitle: "Eşleştirme",
    offerTitle: "Gelen dosyalar",
    pairText: "\"{name}\" ile eşleşiliyor. Diğer ekranda da AYNI kod görünüyorsa onaylayın. Kod farklıysa reddedin.",
    offerText: "\"{from}\" {count} dosya gönderiyor ({total}).",
    more: "… ve {n} dosya daha",
    codesMatch: "Kodlar aynı",
    accept: "Kabul et",
    incoming: "↓ Gelen",
    outgoing: "↑ Giden",
    waiting: "Bekleniyor…",
    waitingAccept: "Karşı tarafın onayı bekleniyor…",
    cancel: "İptal",
    pairFailed: "Eşleşme olmadı: {error}",
    pairedWith: "\"{name}\" ile eşleşildi",
    failed: "Olmadı: {error}",
    done: "Tamamlandı · {files} dosya doğrulandı",
  },
};

const ERRORS_TR = [
  [/could not connect securely to (\S+:\d+)/, "$1 adresine güvenli bağlantı kurulamadı"],
  [/device address is unknown/, "cihazın adresi bilinmiyor"],
  [/unexpected response/, "beklenmeyen yanıt"],
  [/unexpected message/, "beklenmeyen mesaj"],
  [/pairing verification failed/, "eşleştirme doğrulaması başarısız"],
  [/the other device declined pairing/, "karşı taraf eşleşmeyi reddetti"],
  [/the other device closed the connection/, "karşı taraf bağlantıyı kapattı"],
  [/the other device could not verify/, "karşı taraf dosyayı doğrulayamadı"],
  [/the receiver declined/, "alıcı reddetti"],
  [/pairing declined/, "eşleşme reddedildi"],
  [/pairing timed out/, "eşleştirme zaman aşımına uğradı"],
  [/sender cancelled/, "gönderen vazgeçti"],
  [/^cancelled$/, "iptal edildi"],
  [/^declined$/, "reddedildi"],
  [/not paired with this device/, "bu cihazla eşleşmemişsiniz"],
  [/no files to send/, "gönderilecek dosya yok"],
  [/at most (\d+) files per transfer/, "tek seferde en fazla $1 dosya gönderilebilir"],
  [/could not open/, "açılamadı"],
  [/could not read/, "okunamadı"],
  [/file changed while sending/, "dosya gönderim sırasında değişti"],
  [/incompatible version/, "uyumsuz sürüm"],
  [/device is not accepting pairing/, "cihaz eşleşmeye kapalı"],
  [/try again in a moment/, "birazdan tekrar deneyin"],
  [/device is busy/, "cihaz meşgul"],
  [/invalid file count/, "geçersiz dosya sayısı"],
  [/unsafe file (name|path)/, "güvensiz dosya adı"],
  [/empty path/, "boş yol"],
  [/connection lost/, "bağlantı kesildi"],
  [/integrity check failed/, "bütünlük denetimi başarısız"],
  [/no certificate/, "sertifika yok"],
  [/invalid value/, "geçersiz değer"],
  [/invalid file size/, "geçersiz dosya boyutu"],
  [/invalid file path/, "geçersiz dosya yolu"],
  [/folders are nested too deeply/, "klasör derinliği çok fazla"],
  [/unreadable file name/, "dosya adı okunamıyor"],
  [/destination is not a folder/, "hedef klasör değil"],
  [/no free file name found/, "boş dosya adı bulunamadı"],
  [/trusted\.json is corrupted/, "trusted.json bozuk"],
  [/identity file is corrupted/, "kimlik dosyası bozuk"],
  [/message too large \(send fewer files at once\)/, "mesaj çok büyük (tek seferde daha az dosya gönderin)"],
  [/message limit exceeded/, "mesaj sınırı aşıldı"],
  [/deadline has elapsed/, "zaman aşımı"],
  [/Enter an address like 192\.168\.1\.20/, "Adres 192.168.1.20 biçiminde olmalı"],
  [/Select the files to send first/, "Önce gönderilecek dosyaları seçin"],
  [/Folder selection is not available on phones yet/, "Telefonda klasör seçimi henüz yok"],
];

// Saved choice first, otherwise the system language (Turkish or English).
let lang = null;
try { lang = localStorage.getItem("lang"); } catch {}
if (!STRINGS[lang]) lang = navigator.language.toLowerCase().startsWith("tr") ? "tr" : "en";

function t(key, vars = {}) {
  return STRINGS[lang][key].replace(/\{(\w+)\}/g, (_, name) => vars[name]);
}

function errorText(message) {
  const text = String(message);
  return lang === "tr" ? ERRORS_TR.reduce((s, [from, to]) => s.replace(from, to), text) : text;
}

function setLanguage(next) {
  lang = next;
  try { localStorage.setItem("lang", next); } catch {}
  document.documentElement.lang = next;
  for (const node of document.querySelectorAll("[data-t]")) node.textContent = t(node.dataset.t);
  const select = document.getElementById("lang");
  select.value = next;
  select.setAttribute("aria-label", t("language"));
}
