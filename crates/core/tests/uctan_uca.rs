use pairsend_core::{
    collect_items,
    identity::Identity,
    node::Config,
    tls,
    wire::{self, FileMeta, Intent, Msg},
    Event, Node,
};
use sha2::{Digest, Sha256};
use std::{net::SocketAddr, path::Path, sync::Arc, time::Duration};
use tokio::{io::AsyncWriteExt, net::TcpStream, sync::mpsc::UnboundedReceiver, time::timeout};

struct Dev {
    node: Arc<Node>,
    rx: UnboundedReceiver<Event>,
    dir: tempfile::TempDir,
}

impl Dev {
    async fn new(name: &str) -> Dev {
        let dir = tempfile::tempdir().unwrap();
        let (node, rx) = Node::start(Config {
            config_dir: dir.path().join("cfg"),
            download_dir: dir.path().join("in"),
            name: name.into(),
            port: 0,
            discovery: false,
        })
        .await
        .unwrap();
        node.allow_pairing(Duration::from_secs(600));
        Dev { node, rx, dir }
    }
    fn addr(&self) -> Vec<SocketAddr> {
        vec![SocketAddr::from(([127, 0, 0, 1], self.node.port()))]
    }
    fn inbox(&self) -> std::path::PathBuf {
        self.dir.path().join("in")
    }
    async fn next(&mut self) -> Event {
        timeout(Duration::from_secs(20), self.rx.recv()).await.expect("olay gelmedi").unwrap()
    }
    async fn finished(&mut self) -> Option<String> {
        loop {
            if let Event::Finished { error, .. } = self.next().await {
                return error;
            }
        }
    }
    async fn offer(&mut self, ok: bool) -> Vec<FileMeta> {
        match self.next().await {
            Event::Offer { files, reply, .. } => {
                reply.send(ok).unwrap();
                files
            }
            _ => panic!("teklif bekleniyordu"),
        }
    }
    async fn answer_pair(&mut self, ok: bool) -> String {
        match self.next().await {
            Event::PairRequest { code, reply, .. } => {
                reply.send(ok).unwrap();
                code
            }
            _ => panic!("eşleştirme isteği bekleniyordu"),
        }
    }
}

async fn pair(a: &mut Dev, b: &mut Dev, a_ok: bool, b_ok: bool) -> (anyhow::Result<()>, String, String) {
    let node = a.node.clone();
    let addr = b.addr();
    let task = tokio::spawn(async move { node.pair(&addr, None).await });
    let (ca, cb) = tokio::join!(a.answer_pair(a_ok), b.answer_pair(b_ok));
    let result = task.await.unwrap().map(|_| ());
    // İki tarafta da PairEnded bekle: güven kaydı bundan önce yazılır.
    assert!(matches!(a.next().await, Event::PairEnded { .. }));
    assert!(matches!(b.next().await, Event::PairEnded { .. }));
    (result, ca, cb)
}

async fn paired() -> (Dev, Dev) {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    pair(&mut a, &mut b, true, true).await.0.unwrap();
    (a, b)
}

fn tree(root: &Path) -> Vec<String> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            let name = e.file_name().into_string().unwrap();
            if e.path().is_dir() {
                out.extend(tree(&e.path()).into_iter().map(|c| format!("{name}/{c}")));
            } else {
                out.push(name);
            }
        }
    }
    out.sort();
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn eslesme_iki_tarafta_ayni_kodu_gosterir() {
    let (mut a, mut b) = (Dev::new("Bilgisayar").await, Dev::new("Telefon").await);
    let (result, ca, cb) = pair(&mut a, &mut b, true, true).await;
    result.unwrap();
    assert_eq!(ca, cb);
    assert_eq!(a.node.trust.name_of(b.node.fingerprint()).as_deref(), Some("Telefon"));
    assert_eq!(b.node.trust.name_of(a.node.fingerprint()).as_deref(), Some("Bilgisayar"));
}

#[tokio::test(flavor = "multi_thread")]
async fn taraflardan_biri_reddederse_guven_olusmaz() {
    for (a_ok, b_ok) in [(true, false), (false, true)] {
        let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
        let node = a.node.clone();
        let addr = b.addr();
        let task = tokio::spawn(async move { node.pair(&addr, None).await });
        let Event::PairRequest { reply: ra, .. } = a.next().await else { panic!() };
        let Event::PairRequest { reply: rb, .. } = b.next().await else { panic!() };
        // Reddeden önce yanıtlar.
        if a_ok {
            rb.send(b_ok).unwrap();
            let _keep = ra;
            assert!(task.await.unwrap().is_err());
        } else {
            ra.send(a_ok).unwrap();
            let _keep = rb;
            assert!(task.await.unwrap().is_err());
        }
        assert!(matches!(b.next().await, Event::PairEnded { error: Some(_), .. }));
        assert!(a.node.trust.list().is_empty());
        assert!(b.node.trust.list().is_empty());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn dosyalar_birebir_ayni_gelir() {
    let (a, mut b) = paired().await;
    let src = a.dir.path().join("src/Tatil Fotoğrafları");
    std::fs::create_dir_all(src.join("alt")).unwrap();
    let big: Vec<u8> = (0..20_000_003u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    std::fs::write(src.join("büyük video.mp4"), &big).unwrap();
    std::fs::write(src.join("boş.txt"), b"").unwrap();
    std::fs::write(src.join("alt/ç ğ ü.bin"), [0u8, 255, 13, 10]).unwrap();
    let old = std::time::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    std::fs::File::options().write(true).open(src.join("boş.txt")).unwrap().set_modified(old).unwrap();

    a.node.start_send(b.node.fingerprint().into(), b.addr(), collect_items(&[src.clone()]).unwrap());
    assert_eq!(b.offer(true).await.len(), 3);
    assert_eq!(b.finished().await, None);

    let got = b.inbox().join("Tatil Fotoğrafları");
    assert_eq!(std::fs::read(got.join("büyük video.mp4")).unwrap(), big);
    assert_eq!(std::fs::read(got.join("boş.txt")).unwrap(), b"");
    assert_eq!(std::fs::read(got.join("alt/ç ğ ü.bin")).unwrap(), [0u8, 255, 13, 10]);
    assert_eq!(std::fs::metadata(got.join("boş.txt")).unwrap().modified().unwrap(), old);
    assert_eq!(tree(&b.inbox()).len(), 3, "geçici dosya kalmamalı");
}

#[tokio::test(flavor = "multi_thread")]
async fn var_olan_dosyanin_uzerine_yazilmaz() {
    let (mut a, mut b) = paired().await;
    std::fs::create_dir_all(b.inbox()).unwrap();
    std::fs::write(b.inbox().join("rapor.pdf"), b"eski").unwrap();
    let src = a.dir.path().join("rapor.pdf");
    std::fs::write(&src, b"yeni").unwrap();
    a.node.start_send(b.node.fingerprint().into(), b.addr(), collect_items(&[src]).unwrap());
    b.offer(true).await;
    assert_eq!(b.finished().await, None);
    assert_eq!(a.finished().await, None);
    assert_eq!(std::fs::read(b.inbox().join("rapor.pdf")).unwrap(), b"eski");
    assert_eq!(std::fs::read(b.inbox().join("rapor (1).pdf")).unwrap(), b"yeni");
}

#[tokio::test(flavor = "multi_thread")]
async fn reddedilen_teklif_hicbir_sey_yazmaz() {
    let (mut a, mut b) = paired().await;
    let src = a.dir.path().join("x.txt");
    std::fs::write(&src, b"x").unwrap();
    a.node.start_send(b.node.fingerprint().into(), b.addr(), collect_items(&[src]).unwrap());
    b.offer(false).await;
    assert!(a.finished().await.unwrap().contains("declined"));
    assert!(tree(&b.inbox()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn eslesmemis_cihaz_dosya_gonderemez() {
    let (mut a, b) = (Dev::new("A").await, Dev::new("B").await);
    a.node.trust.add(b.node.fingerprint(), "B").unwrap(); // yalnızca tek taraflı
    let src = a.dir.path().join("x.txt");
    std::fs::write(&src, b"x").unwrap();
    a.node.start_send(b.node.fingerprint().into(), b.addr(), collect_items(&[src]).unwrap());
    assert!(a.finished().await.unwrap().contains("not paired"));
    assert!(tree(&b.inbox()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn baska_cihaz_kiliginda_saldirgan_dosyayi_alamaz() {
    let (mut a, b) = paired().await;
    let evil = Dev::new("B").await; // aynı adı kullanıyor, anahtarı farklı
    let src = a.dir.path().join("gizli.txt");
    std::fs::write(&src, b"gizli").unwrap();
    a.node.start_send(b.node.fingerprint().into(), evil.addr(), collect_items(&[src]).unwrap());
    assert!(a.finished().await.unwrap().contains("could not connect securely"));
    assert!(tree(&evil.inbox()).is_empty());
}

/// Eşleşmiş ama kötü niyetli bir cihazı taklit eden ham istemci.
async fn raw(victim: &Dev, files: Vec<FileMeta>) -> (tokio_rustls::client::TlsStream<TcpStream>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let id = Identity::load_or_create(dir.path()).unwrap();
    victim.node.trust.add(&id.fingerprint, "kötü").unwrap();
    let s = again(victim, dir.path(), files).await;
    (s, dir)
}

/// Another connection with the identity stored in `keys`.
async fn again(victim: &Dev, keys: &Path, files: Vec<FileMeta>) -> tokio_rustls::client::TlsStream<TcpStream> {
    let id = Identity::load_or_create(keys).unwrap();
    let tcp = TcpStream::connect(victim.addr()[0]).await.unwrap();
    let cfg = tls::client_config(&id, None).unwrap();
    let name = rustls::pki_types::ServerName::try_from("pairsend").unwrap();
    let mut s = tokio_rustls::TlsConnector::from(cfg).connect(name, tcp).await.unwrap();
    wire::write(&mut s, &Msg::Hello { version: wire::VERSION, name: "kötü".into(), intent: Intent::Send }).await.unwrap();
    assert!(matches!(wire::read(&mut s, wire::SMALL).await.unwrap(), Msg::Ready));
    wire::write(&mut s, &Msg::Offer { files }).await.unwrap();
    s
}

fn meta(path: &str, size: u64) -> FileMeta {
    FileMeta { path: path.into(), size, mtime: None }
}

#[tokio::test(flavor = "multi_thread")]
async fn klasor_disina_yazma_girisimi_reddedilir() {
    let b = Dev::new("B").await;
    for bad in ["../kacak", "/etc/passwd", "a/../../kacak", "..\\kacak", "a//b"] {
        let (mut s, _d) = raw(&b, vec![meta(bad, 1)]).await;
        assert!(matches!(wire::read(&mut s, wire::SMALL).await.unwrap(), Msg::Reject { .. }), "{bad}");
    }
    assert!(tree(b.dir.path()).iter().all(|p| p.starts_with("cfg/")));
}

#[tokio::test(flavor = "multi_thread")]
async fn bozuk_icerik_kaydedilmez() {
    let mut b = Dev::new("B").await;
    let (mut s, _d) = raw(&b, vec![meta("a.bin", 3)]).await;
    b.offer(true).await;
    assert!(matches!(wire::read(&mut s, wire::SMALL).await.unwrap(), Msg::Accept));
    s.write_all(b"abc").await.unwrap();
    wire::write(&mut s, &Msg::FileEnd { sha256: hex::encode(Sha256::digest(b"abd")) }).await.unwrap();
    assert!(b.finished().await.unwrap().contains("integrity"));
    assert!(tree(&b.inbox()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn yarida_kesilen_aktarim_iz_birakmaz() {
    let mut b = Dev::new("B").await;
    let (mut s, _d) = raw(&b, vec![meta("a.bin", 1_000_000)]).await;
    b.offer(true).await;
    assert!(matches!(wire::read(&mut s, wire::SMALL).await.unwrap(), Msg::Accept));
    s.write_all(&[7; 1000]).await.unwrap();
    s.shutdown().await.unwrap();
    drop(s);
    assert!(b.finished().await.is_some());
    assert!(tree(&b.inbox()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn alici_iptal_edebilir() {
    let mut b = Dev::new("B").await;
    let (mut s, _d) = raw(&b, vec![meta("a.bin", 5_000_000)]).await;
    let Event::Offer { id, reply, .. } = b.next().await else { panic!() };
    reply.send(true).unwrap();
    assert!(matches!(wire::read(&mut s, wire::SMALL).await.unwrap(), Msg::Accept));
    s.write_all(&[7; 100_000]).await.unwrap();
    s.flush().await.unwrap();
    assert!(matches!(b.next().await, Event::Progress { .. }));
    b.node.cancel(id);
    assert!(b.finished().await.unwrap().contains("cancelled"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(tree(&b.inbox()).is_empty());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn sembolik_bag_uzerinden_disari_yazilmaz() {
    let mut b = Dev::new("B").await;
    let outside = b.dir.path().join("disari");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(b.inbox()).unwrap();
    std::os::unix::fs::symlink(&outside, b.inbox().join("klasor")).unwrap();
    let (mut s, _d) = raw(&b, vec![meta("klasor/a.bin", 1)]).await;
    b.offer(true).await;
    assert!(matches!(wire::read(&mut s, wire::SMALL).await.unwrap(), Msg::Accept));
    s.write_all(b"z").await.unwrap();
    wire::write(&mut s, &Msg::FileEnd { sha256: hex::encode(Sha256::digest(b"z")) }).await.unwrap();
    assert!(b.finished().await.is_none());
    assert!(tree(&outside).is_empty());
    assert_eq!(std::fs::read(b.inbox().join("klasor (1)/a.bin")).unwrap(), b"z");
}

#[tokio::test(flavor = "multi_thread")]
async fn eslestirme_kapaliyken_istek_reddedilir() {
    let (a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    b.node.close_pairing();
    assert_eq!(b.node.pairing_seconds(), 0);
    let err = a.node.pair(&b.addr(), None).await.unwrap_err();
    assert!(err.to_string().contains("pairing is closed"), "{err}");
    // The person at the other device never saw a question.
    assert!(b.rx.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn reddedilen_eslesme_hemen_tekrar_denenemez() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let node = a.node.clone();
    let addr = b.addr();
    let task = tokio::spawn(async move { node.pair(&addr, None).await });
    let Event::PairRequest { reply: _keep, .. } = a.next().await else { panic!() };
    b.answer_pair(false).await;
    assert!(task.await.unwrap().is_err());
    assert!(matches!(b.next().await, Event::PairEnded { .. }));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let err = a.node.pair(&b.addr(), None).await.unwrap_err();
    assert!(err.to_string().contains("try again"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn kayit_olayi_dosyanin_yerini_bildirir_ve_klasor_degistirilebilir() {
    let (a, mut b) = paired().await;
    let other = b.dir.path().join("secilen");
    b.node.set_download_dir(other.clone());
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("foto.jpg"), b"eski").unwrap();
    let source = a.dir.path().join("foto.jpg");
    std::fs::write(&source, b"yeni dosya").unwrap();
    a.node.start_send(b.node.fingerprint().into(), b.addr(), collect_items(&[source]).unwrap());
    let Event::Offer { fingerprint, reply, .. } = b.next().await else { panic!() };
    assert_eq!(fingerprint, a.node.fingerprint());
    reply.send(true).unwrap();
    let saved = loop {
        if let Event::Saved { path, size, from, .. } = b.next().await {
            assert_eq!((size, from.as_str()), (10, "A"));
            break path;
        }
    };
    // The file already there is left alone.
    assert_eq!(saved, other.join("foto (1).jpg"));
    assert_eq!(std::fs::read(other.join("foto.jpg")).unwrap(), b"eski");
    assert_eq!(std::fs::read(saved).unwrap(), b"yeni dosya");
    assert!(b.finished().await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn durdurulan_sunucu_baglanti_kabul_etmez_ve_yeniden_baslar() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let port = b.node.port();
    b.node.stop_server().await;
    assert!(!b.node.running());
    assert!(a.node.pair(&b.addr(), None).await.is_err());
    b.node.start_server(port).await.unwrap();
    assert!(b.node.running());
    assert_eq!(b.node.port(), port);
    pair(&mut a, &mut b, true, true).await.0.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn durdurmak_bekleyen_istegi_ve_gelen_aktarimi_keser() {
    // Waiting for approval.
    let mut b = Dev::new("B").await;
    let (mut s, _d) = raw(&b, vec![meta("a.bin", 5_000_000)]).await;
    let Event::Offer { reply, .. } = b.next().await else { panic!() };
    b.node.stop_server().await;
    assert!(reply.send(true).is_err());
    assert!(wire::read(&mut s, wire::SMALL).await.is_err());

    // Already receiving.
    let mut b = Dev::new("B").await;
    let (mut s, _d) = raw(&b, vec![meta("a.bin", 5_000_000)]).await;
    b.offer(true).await;
    assert!(matches!(wire::read(&mut s, wire::SMALL).await.unwrap(), Msg::Accept));
    s.write_all(&[7; 100_000]).await.unwrap();
    s.flush().await.unwrap();
    b.node.stop_server().await;
    assert!(b.finished().await.unwrap().contains("cancelled"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(tree(&b.inbox()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn degisen_cihaz_adi_eslesmede_kullanilir() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    b.node.set_name("Salon bilgisayarı");
    pair(&mut a, &mut b, true, true).await.0.unwrap();
    assert_eq!(a.node.trust.name_of(b.node.fingerprint()).as_deref(), Some("Salon bilgisayarı"));
}

#[tokio::test(flavor = "multi_thread")]
async fn basarili_eslesmeden_sonra_kapi_kapanir() {
    let (a, b) = paired().await;
    assert_eq!(b.node.pairing_seconds(), 0);
    // The side that asked keeps its own setting.
    assert!(a.node.pairing_seconds() > 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn listeden_secilen_cihaz_yerine_baskasi_yanit_veremez() {
    let (a, b) = (Dev::new("A").await, Dev::new("B").await);
    let mut evil = Dev::new("B").await;
    // The user picked B, but the address that was announced leads elsewhere.
    let err = a.node.pair(&evil.addr(), Some(b.node.fingerprint())).await.unwrap_err();
    assert!(err.to_string().contains("could not connect securely"), "{err}");
    assert!(evil.rx.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn yanit_vermeyen_sahte_adresler_gonderimi_geciktirmez() {
    let (a, mut b) = paired().await;
    // Accepts TCP connections and then says nothing.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut addrs = vec![silent.local_addr().unwrap()];
    addrs.extend(b.addr());
    let source = a.dir.path().join("x.txt");
    std::fs::write(&source, b"x").unwrap();
    let start = std::time::Instant::now();
    a.node.start_send(b.node.fingerprint().into(), addrs, collect_items(&[source]).unwrap());
    b.offer(true).await;
    assert!(b.finished().await.is_none());
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[tokio::test(flavor = "multi_thread")]
async fn tek_makine_butun_baglantilari_isgal_edemez() {
    let b = Dev::new("B").await;
    let mut held = Vec::new();
    for _ in 0..6 {
        held.push(TcpStream::connect(b.addr()[0]).await.unwrap());
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    // The seventh from the same address is closed at once.
    let mut extra = TcpStream::connect(b.addr()[0]).await.unwrap();
    let mut byte = [0u8; 1];
    let read = timeout(Duration::from_secs(3), tokio::io::AsyncReadExt::read(&mut extra, &mut byte)).await;
    assert!(matches!(read, Ok(Ok(0)) | Ok(Err(_))), "the connection stayed open");
}

#[tokio::test(flavor = "multi_thread")]
async fn bir_cihazdan_ayni_anda_tek_istek_beklenir() {
    let mut b = Dev::new("B").await;
    let (_first, dir) = raw(&b, vec![meta("a.bin", 1)]).await;
    let Event::Offer { reply: _waiting, .. } = b.next().await else { panic!() };
    let mut second = again(&b, dir.path(), vec![meta("b.bin", 1)]).await;
    assert!(matches!(wire::read(&mut second, wire::SMALL).await.unwrap(), Msg::Reject { .. }));
    assert!(b.rx.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn eslesme_kaldirilinca_bekleyen_ve_suren_aktarim_durur() {
    // Still waiting for approval.
    let mut b = Dev::new("B").await;
    let (mut s, dir) = raw(&b, vec![meta("a.bin", 5_000_000)]).await;
    let Event::Offer { reply, fingerprint, .. } = b.next().await else { panic!() };
    b.node.unpair(&fingerprint).unwrap();
    reply.send(true).unwrap();
    assert!(matches!(wire::read(&mut s, wire::SMALL).await.unwrap(), Msg::Reject { .. }));
    assert!(b.finished().await.is_some());
    drop(dir);

    // Already receiving.
    let mut b = Dev::new("B").await;
    let (mut s, _d) = raw(&b, vec![meta("a.bin", 5_000_000)]).await;
    let Event::Offer { reply, fingerprint, .. } = b.next().await else { panic!() };
    reply.send(true).unwrap();
    assert!(matches!(wire::read(&mut s, wire::SMALL).await.unwrap(), Msg::Accept));
    s.write_all(&[7; 100_000]).await.unwrap();
    s.flush().await.unwrap();
    b.node.unpair(&fingerprint).unwrap();
    assert!(b.finished().await.unwrap().contains("cancelled"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(tree(&b.inbox()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn var_olan_klasorun_icine_dosya_eklenemez() {
    let mut b = Dev::new("B").await;
    std::fs::create_dir_all(b.inbox().join("kurulum")).unwrap();
    std::fs::write(b.inbox().join("kurulum/setup.exe"), b"eski").unwrap();
    let (mut s, _d) = raw(&b, vec![meta("kurulum/version.dll", 1), meta("kurulum/alt/b.txt", 1)]).await;
    b.offer(true).await;
    assert!(matches!(wire::read(&mut s, wire::SMALL).await.unwrap(), Msg::Accept));
    for _ in 0..2 {
        s.write_all(b"z").await.unwrap();
        wire::write(&mut s, &Msg::FileEnd { sha256: hex::encode(Sha256::digest(b"z")) }).await.unwrap();
        assert!(matches!(wire::read(&mut s, wire::SMALL).await.unwrap(), Msg::FileAck { ok: true }));
    }
    assert!(b.finished().await.is_none());
    assert_eq!(tree(&b.inbox()), ["kurulum (1)/alt/b.txt", "kurulum (1)/version.dll", "kurulum/setup.exe"]);
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn gelen_dosya_internetten_indirilmis_olarak_isaretlenir() {
    let (a, mut b) = paired().await;
    let source = a.dir.path().join("a.exe");
    std::fs::write(&source, b"MZ").unwrap();
    a.node.start_send(b.node.fingerprint().into(), b.addr(), collect_items(&[source]).unwrap());
    b.offer(true).await;
    assert!(b.finished().await.is_none());
    let mut stream = b.inbox().join("a.exe").into_os_string();
    stream.push(":Zone.Identifier");
    assert!(std::fs::read_to_string(stream).unwrap().contains("ZoneId=3"));
}

#[test]
fn eslesme_kodu_secenekleri_gercek_kodu_icerir() {
    for _ in 0..200 {
        let choices = pairsend_core::node::code_choices("012 345");
        assert_eq!(choices.len(), 3);
        assert_eq!(choices.iter().filter(|c| *c == "012 345").count(), 1);
        assert!(choices.iter().all(|c| c.len() == 7));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn art_arda_basarisiz_denemeler_eslestirmeyi_kapatir_ama_baskasini_hemen_engellemez() {
    let b = Dev::new("B").await;
    // Ask and hang up: nothing reaches the screen, and this address has to wait.
    let dir = tempfile::tempdir().unwrap();
    let id = Identity::load_or_create(dir.path()).unwrap();
    let tcp = TcpStream::connect(b.addr()[0]).await.unwrap();
    let name = rustls::pki_types::ServerName::try_from("pairsend").unwrap();
    let mut s = tokio_rustls::TlsConnector::from(tls::client_config(&id, None).unwrap()).connect(name, tcp).await.unwrap();
    wire::write(&mut s, &Msg::Hello { version: wire::VERSION, name: "x".into(), intent: Intent::Pair }).await.unwrap();
    s.shutdown().await.unwrap();
    drop(s);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let a = Dev::new("A").await;
    let err = a.node.pair(&b.addr(), None).await.unwrap_err();
    assert!(err.to_string().contains("try again"), "{err}");
    assert!(b.node.pairing_seconds() > 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn art_arda_reddedilen_cihaz_bir_sure_soru_sorduramaz() {
    let mut b = Dev::new("B").await;
    let (_s, dir) = raw(&b, vec![meta("a.bin", 1)]).await;
    for round in 0..3 {
        let mut s = if round == 0 { None } else { Some(again(&b, dir.path(), vec![meta("a.bin", 1)]).await) };
        b.offer(false).await;
        assert!(b.finished().await.is_some());
        if let Some(s) = s.as_mut() {
            assert!(matches!(wire::read(s, wire::SMALL).await.unwrap(), Msg::Reject { .. }));
        }
    }
    let mut fourth = again(&b, dir.path(), vec![meta("a.bin", 1)]).await;
    let Msg::Reject { reason } = wire::read(&mut fourth, wire::SMALL).await.unwrap() else { panic!() };
    assert!(reason.contains("try again"), "{reason}");
    assert!(b.rx.try_recv().is_err());
}
