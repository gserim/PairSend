//! Eşleştirme ve aktarım.

use crate::{
    discovery::{self, Peers},
    identity::{fingerprint, Identity},
    origin, paths, tls,
    trust::TrustStore,
    wire::{self, FileMeta, Intent, Msg},
};
use anyhow::{anyhow, bail, Context, Result};
use rustls::pki_types::ServerName;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering},
        Arc, Mutex, RwLock,
    },
    time::{Duration, Instant, UNIX_EPOCH},
};
use tokio::{
    io::{split, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{mpsc, oneshot},
    task::{AbortHandle, JoinHandle, JoinSet},
    time::timeout,
};
use tokio_rustls::{TlsAcceptor, TlsConnector};

const CHUNK: usize = 512 * 1024;
const MAX_FILES: usize = 10_000;
const CONNECT: Duration = Duration::from_secs(5);
const HANDSHAKE: Duration = Duration::from_secs(10);
const IDLE: Duration = Duration::from_secs(60);
const HUMAN: Duration = Duration::from_secs(120);
const COOLDOWN: Duration = Duration::from_secs(10);
/// Failed pairing attempts one opening survives. It bounds how often somebody in the
/// middle can try for a code that matches by chance.
const MAX_PAIR_FAILURES: u32 = 20;
/// This many refused or withdrawn requests within `OFFER_MEMORY` pause a device.
const MAX_REFUSED_OFFERS: usize = 3;
const OFFER_MEMORY: Duration = Duration::from_secs(60);
/// Connections that have not got as far as an accepted transfer.
const MAX_CONNECTIONS: usize = 64;
const MAX_PER_ADDRESS: usize = 6;
/// Büyük dosyanın diske yazılmasının tamamlanması uzun sürebilir.
const FLUSH: Duration = Duration::from_secs(600);

/// Arayüzün (GUI/CLI) dinlediği olaylar.
pub enum Event {
    /// Kullanıcı iki ekrandaki kodun aynı olduğunu onaylamalı.
    PairRequest { name: String, fingerprint: String, code: String, incoming: bool, reply: oneshot::Sender<bool> },
    PairEnded { fingerprint: String, name: String, error: Option<String> },
    /// Gelen dosya isteği.
    Offer { id: u64, from: String, fingerprint: String, files: Vec<FileMeta>, reply: oneshot::Sender<bool> },
    /// One received file passed its integrity check and is in place.
    Saved { id: u64, from: String, path: PathBuf, size: u64 },
    Progress { id: u64, peer: String, incoming: bool, file: String, done: u64, total: u64 },
    Finished { id: u64, peer: String, incoming: bool, files: usize, error: Option<String> },
}

pub enum Source {
    Path(PathBuf),
    /// Açık dosya (Android'de content:// adresleri için).
    File(std::fs::File),
}

pub struct SendItem {
    pub meta: FileMeta,
    pub source: Source,
}

pub struct Node {
    identity: Identity,
    pub trust: TrustStore,
    pub peers: Peers,
    name: RwLock<String>,
    port: AtomicU16,
    download_dir: RwLock<PathBuf>,
    acceptor: TlsAcceptor,
    /// The task accepting connections; `None` while receiving is stopped.
    server: Mutex<Option<(oneshot::Sender<()>, JoinHandle<()>)>>,
    events: mpsc::UnboundedSender<Event>,
    visible: AtomicBool,
    next_id: AtomicU64,
    pairing: AtomicBool,
    /// Whether new devices may ask to pair, and who has to wait.
    gate: Mutex<Gate>,
    /// Devices with a request waiting for an answer: one each.
    offering: Mutex<HashSet<String>>,
    /// Recently refused or withdrawn requests per device.
    refused: Mutex<HashMap<String, Vec<Instant>>>,
    transfers: Mutex<HashMap<u64, Transfer>>,
}

#[derive(Default)]
struct Gate {
    until: Option<Instant>,
    failures: u32,
    /// Addresses whose last attempt failed: only they have to wait, so that one
    /// machine cannot keep everybody else from pairing.
    paused: HashMap<IpAddr, Instant>,
}

impl Gate {
    fn failed(&mut self, from: IpAddr) {
        self.paused.retain(|_, t| t.elapsed() < COOLDOWN);
        self.paused.insert(from, Instant::now());
        self.failures += 1;
        if self.failures >= MAX_PAIR_FAILURES {
            self.until = None;
        }
    }
}

struct Transfer {
    handle: AbortHandle,
    peer: String,
    fingerprint: String,
    incoming: bool,
}

pub struct Config {
    pub config_dir: PathBuf,
    pub download_dir: PathBuf,
    pub name: String,
    /// 0 = rastgele boş port.
    pub port: u16,
    pub discovery: bool,
}

/// Başka cihazdan gelen veya ona gösterilecek ad.
pub(crate) fn clean_name(s: &str) -> String {
    let n: String = s
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        .take(40)
        .collect();
    let n = n.trim();
    if n.is_empty() { "Unnamed device".into() } else { n.into() }
}

impl Node {
    /// Dinlemeye (ve istenirse ağda görünmeye) başlar.
    pub async fn start(cfg: Config) -> Result<(Arc<Node>, mpsc::UnboundedReceiver<Event>)> {
        let identity = Identity::load_or_create(&cfg.config_dir)?;
        let trust = TrustStore::load(cfg.config_dir.join("trusted.json"))?;
        let acceptor = TlsAcceptor::from(tls::server_config(&identity)?);
        let (tx, rx) = mpsc::unbounded_channel();
        let node = Arc::new(Node {
            port: AtomicU16::new(0),
            acceptor,
            server: Mutex::default(),
            identity,
            trust,
            peers: Peers::default(),
            name: RwLock::new(clean_name(&cfg.name)),
            download_dir: RwLock::new(cfg.download_dir),
            events: tx,
            visible: AtomicBool::new(true),
            next_id: AtomicU64::new(1),
            pairing: AtomicBool::new(false),
            gate: Mutex::default(),
            offering: Mutex::default(),
            refused: Mutex::default(),
            transfers: Mutex::default(),
        });
        node.start_server(cfg.port).await?;
        if cfg.discovery {
            let n = node.clone();
            tokio::spawn(async move {
                if let Err(e) = discovery::run(n).await {
                    eprintln!("could not start device discovery: {e}");
                }
            });
        }
        Ok((node, rx))
    }

    pub fn name(&self) -> String {
        self.name.read().unwrap().clone()
    }
    /// Used from the next announcement and connection on. Devices that are already
    /// paired keep showing the name they stored when pairing.
    pub fn set_name(&self, name: &str) {
        *self.name.write().unwrap() = clean_name(name);
    }
    pub fn port(&self) -> u16 {
        self.port.load(Ordering::Relaxed)
    }
    pub fn running(&self) -> bool {
        self.server.lock().unwrap().is_some()
    }

    /// (Re)starts listening. If `port` is taken, any free port is used instead.
    pub async fn start_server(self: &Arc<Self>, port: u16) -> Result<()> {
        self.stop_server().await;
        let listener = match TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
            Ok(l) => l,
            Err(_) => TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await?,
        };
        self.port.store(listener.local_addr()?.port(), Ordering::Relaxed);
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(accept_loop(self.clone(), listener, self.acceptor.clone(), stopped));
        // A concurrent start loses its stop signal here and closes by itself.
        *self.server.lock().unwrap() = Some((stop, task));
        Ok(())
    }

    /// Closes the port, drops open requests and cancels incoming transfers.
    pub async fn stop_server(&self) {
        let server = self.server.lock().unwrap().take();
        let Some((stop, task)) = server else { return };
        let _ = stop.send(());
        let _ = task.await;
        self.cancel_where(|t| t.incoming);
    }

    fn cancel_where(&self, wanted: impl Fn(&Transfer) -> bool) {
        let ids: Vec<u64> =
            self.transfers.lock().unwrap().iter().filter(|(_, t)| wanted(t)).map(|(id, _)| *id).collect();
        for id in ids {
            self.cancel(id);
        }
    }

    /// Lets new devices ask to pair for a while. Outside that time their requests are
    /// refused and the device's name is not announced on the network.
    pub fn allow_pairing(&self, time: Duration) {
        let mut gate = self.gate.lock().unwrap();
        gate.until = Instant::now().checked_add(time);
        gate.failures = 0;
    }
    pub fn close_pairing(&self) {
        self.gate.lock().unwrap().until = None;
    }
    /// Seconds left; 0 while closed.
    pub fn pairing_seconds(&self) -> u64 {
        let until = self.gate.lock().unwrap().until;
        let left = until.map_or(Duration::ZERO, |t| t.saturating_duration_since(Instant::now()));
        left.as_secs() + u64::from(left.subsec_nanos() > 0)
    }

    /// Forgets a paired device and stops whatever is running with it.
    pub fn unpair(&self, fp: &str) -> Result<()> {
        self.trust.remove(fp)?;
        self.cancel_where(|t| t.fingerprint == fp);
        Ok(())
    }

    pub fn fingerprint(&self) -> &str {
        &self.identity.fingerprint
    }
    pub fn download_dir(&self) -> PathBuf {
        self.download_dir.read().unwrap().clone()
    }
    pub fn set_download_dir(&self, dir: PathBuf) {
        *self.download_dir.write().unwrap() = dir;
    }
    pub fn visible(&self) -> bool {
        self.visible.load(Ordering::Relaxed)
    }
    pub fn set_visible(&self, v: bool) {
        self.visible.store(v, Ordering::Relaxed)
    }

    fn emit(&self, e: Event) {
        let _ = self.events.send(e);
    }

    fn new_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    async fn connect(&self, addrs: &[SocketAddr], pin: Option<String>) -> Result<tokio_rustls::client::TlsStream<TcpStream>> {
        let connector = TlsConnector::from(tls::client_config(&self.identity, pin)?);
        let mut addrs = addrs.to_vec();
        addrs.sort();
        addrs.dedup();
        // Duyurular sahte olabilir: hepsi aynı anda denenir, böylece sahte bir adres
        // gerçek cihazı geciktiremez. Doğru kimliği kanıtlayan ilk adres kazanır.
        let mut attempts = JoinSet::new();
        for addr in addrs {
            let connector = connector.clone();
            attempts.spawn(async move {
                let attempt = async {
                    let tcp = timeout(CONNECT, TcpStream::connect(addr)).await??;
                    let name = ServerName::from(addr.ip());
                    Ok::<_, anyhow::Error>(timeout(HANDSHAKE, connector.connect(name, tcp)).await??)
                };
                attempt.await.map_err(|e| e.context(format!("could not connect securely to {addr}")))
            });
        }
        let mut last = anyhow!("device address is unknown");
        while let Some(done) = attempts.join_next().await {
            match done? {
                Ok(stream) => return Ok(stream),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    // ───────────── Eşleştirme ─────────────

    /// Karşı cihaza eşleşme isteği gönderir. Kod onayı `Event::PairRequest` ile istenir.
    /// `expected` is the fingerprint of the device the user picked from the list; it is
    /// `None` only when an address was typed in.
    pub async fn pair(&self, addrs: &[SocketAddr], expected: Option<&str>) -> Result<String> {
        let mut stream = self.connect(addrs, expected.map(String::from)).await?;
        let (peer_fp, exporter) = session(stream.get_ref().1)?;
        let nonce: [u8; 32] = rand::random();
        wire::write(&mut stream, &Msg::Hello { version: wire::VERSION, name: self.name(), intent: Intent::Pair }).await?;
        // Önce taahhüt: aradaki bir saldırgan kodu eşitleyecek değer seçemez.
        wire::write(&mut stream, &Msg::PairCommit { commit: commitment(&nonce) }).await?;
        let (their_nonce, name) = match timeout(HANDSHAKE, wire::read(&mut stream, wire::SMALL)).await?? {
            Msg::PairNonce { nonce, name } => (decode32(&nonce)?, clean_name(&name)),
            Msg::Reject { reason } => bail!("{}", clean_name(&reason)),
            _ => bail!("unexpected response"),
        };
        wire::write(&mut stream, &Msg::PairReveal { nonce: hex::encode(nonce) }).await?;
        let code = pair_code(&exporter, self.fingerprint(), &peer_fp, &nonce, &their_nonce);
        self.confirm_pair(stream, peer_fp.clone(), name, code, false).await?;
        Ok(peer_fp)
    }

    async fn answer_pair<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        mut stream: S,
        peer_fp: String,
        name: String,
        exporter: [u8; 32],
    ) -> Result<()> {
        let commit = match timeout(HANDSHAKE, wire::read(&mut stream, wire::SMALL)).await?? {
            Msg::PairCommit { commit } => commit,
            _ => bail!("unexpected message"),
        };
        let nonce: [u8; 32] = rand::random();
        wire::write(&mut stream, &Msg::PairNonce { nonce: hex::encode(nonce), name: self.name() }).await?;
        let their_nonce = match timeout(HANDSHAKE, wire::read(&mut stream, wire::SMALL)).await?? {
            Msg::PairReveal { nonce } => decode32(&nonce)?,
            _ => bail!("unexpected message"),
        };
        if commitment(&their_nonce) != commit {
            bail!("pairing verification failed");
        }
        let code = pair_code(&exporter, &peer_fp, self.fingerprint(), &their_nonce, &nonce);
        self.confirm_pair(stream, peer_fp, name, code, true).await
    }

    /// İki taraf da onaylarsa karşılıklı güven kaydedilir.
    async fn confirm_pair<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        stream: S,
        peer_fp: String,
        name: String,
        code: String,
        incoming: bool,
    ) -> Result<()> {
        let (reply, mut answer) = oneshot::channel();
        self.emit(Event::PairRequest { name: name.clone(), fingerprint: peer_fp.clone(), code, incoming, reply });
        let (mut r, mut w) = split(stream);
        let exchange = async {
            let theirs = wire::read(&mut r, wire::SMALL);
            tokio::pin!(theirs);
            let (mut mine_ok, mut theirs_ok) = (false, false);
            while !(mine_ok && theirs_ok) {
                tokio::select! {
                    a = &mut answer, if !mine_ok => {
                        let ok = a.unwrap_or(false);
                        wire::write(&mut w, &Msg::PairConfirm { ok }).await?;
                        if !ok { bail!("pairing declined"); }
                        mine_ok = true;
                    }
                    m = &mut theirs, if !theirs_ok => match m.context("the other device closed the connection")? {
                        Msg::PairConfirm { ok: true } => theirs_ok = true,
                        _ => bail!("the other device declined pairing"),
                    }
                }
            }
            let _ = w.shutdown().await;
            Ok(())
        };
        let result: Result<()> = match timeout(HUMAN, exchange).await {
            Ok(r) => r,
            Err(_) => Err(anyhow!("pairing timed out")),
        };
        let result = result.and_then(|()| self.trust.add(&peer_fp, &name));
        // One new device per opening. Closed before anyone hears that it worked.
        if incoming && result.is_ok() {
            self.close_pairing();
        }
        self.emit(Event::PairEnded { fingerprint: peer_fp, name, error: result.as_ref().err().map(|e| format!("{e:#}")) });
        result
    }

    // ───────────── Gönderme ─────────────

    /// Aktarımı arka planda başlatır; sonuç `Event::Finished` ile bildirilir.
    pub fn start_send(self: &Arc<Self>, fp: String, addrs: Vec<SocketAddr>, items: Vec<SendItem>) -> u64 {
        let id = self.new_id();
        let peer = self.trust.name_of(&fp).unwrap_or_default();
        let count = items.len();
        let node = self.clone();
        let p = peer.clone();
        let target = fp.clone();
        let mut transfers = self.transfers.lock().unwrap();
        let task = tokio::spawn(async move {
            let result = node.send(id, &fp, &addrs, items).await;
            node.finish(id, p, false, count, result);
        });
        transfers.insert(id, Transfer { handle: task.abort_handle(), peer, fingerprint: target, incoming: false });
        id
    }

    pub fn cancel(&self, id: u64) {
        let entry = self.transfers.lock().unwrap().remove(&id);
        if let Some(Transfer { handle, peer, incoming, .. }) = entry {
            handle.abort();
            self.emit(Event::Finished { id, peer, incoming, files: 0, error: Some("cancelled".into()) });
        }
    }

    fn finish(&self, id: u64, peer: String, incoming: bool, files: usize, result: Result<()>) {
        if self.transfers.lock().unwrap().remove(&id).is_some() {
            self.emit(Event::Finished { id, peer, incoming, files, error: result.err().map(|e| format!("{e:#}")) });
        }
    }

    async fn send(&self, id: u64, fp: &str, addrs: &[SocketAddr], items: Vec<SendItem>) -> Result<()> {
        let peer = self.trust.name_of(fp).context("not paired with this device")?;
        if items.is_empty() {
            bail!("no files to send");
        }
        if items.len() > MAX_FILES {
            bail!("at most {MAX_FILES} files per transfer");
        }
        // pin: yalnızca eşleşilen anahtarın sahibi bağlantıyı tamamlayabilir.
        let mut stream = self.connect(addrs, Some(fp.to_string())).await?;
        wire::write(&mut stream, &Msg::Hello { version: wire::VERSION, name: self.name(), intent: Intent::Send }).await?;
        expect_ok(timeout(HANDSHAKE, wire::read(&mut stream, wire::SMALL)).await??)?;
        let files: Vec<FileMeta> = items.iter().map(|i| i.meta.clone()).collect();
        let total = total_size(&files)?;
        wire::write(&mut stream, &Msg::Offer { files }).await?;
        let mut progress = Progress::new(self, id, peer, false, total);
        // An empty file name means: waiting for the receiver to accept.
        progress.add(0, "");
        expect_ok(timeout(HUMAN + HANDSHAKE, wire::read(&mut stream, wire::SMALL)).await??)?;

        let mut buf = vec![0u8; CHUNK];
        for item in items {
            let mut file = match item.source {
                Source::Path(p) => tokio::fs::File::open(&p).await.with_context(|| format!("could not open: {}", p.display()))?,
                Source::File(f) => tokio::fs::File::from_std(f),
            };
            let mut hash = Sha256::new();
            let mut left = item.meta.size;
            while left > 0 {
                let want = left.min(CHUNK as u64) as usize;
                let n = file.read(&mut buf[..want]).await?;
                if n == 0 {
                    bail!("file changed while sending: {}", item.meta.path);
                }
                hash.update(&buf[..n]);
                timeout(IDLE, stream.write_all(&buf[..n])).await??;
                left -= n as u64;
                progress.add(n as u64, &item.meta.path);
            }
            if file.read(&mut buf[..1]).await? != 0 {
                bail!("file changed while sending: {}", item.meta.path);
            }
            wire::write(&mut stream, &Msg::FileEnd { sha256: hex::encode(hash.finalize()) }).await?;
            match timeout(FLUSH, wire::read(&mut stream, wire::SMALL)).await?? {
                Msg::FileAck { ok: true } => {}
                _ => bail!("the other device could not verify: {}", item.meta.path),
            }
        }
        let _ = stream.shutdown().await;
        Ok(())
    }

    // ───────────── Alma ─────────────

    async fn handle(self: Arc<Self>, tcp: TcpStream, from: IpAddr, acceptor: TlsAcceptor) -> Result<()> {
        let mut stream = timeout(HANDSHAKE, acceptor.accept(tcp)).await??;
        let (peer_fp, exporter) = session(stream.get_ref().1)?;
        let (name, intent) = match timeout(HANDSHAKE, wire::read(&mut stream, wire::SMALL)).await?? {
            Msg::Hello { version: wire::VERSION, name, intent } => (clean_name(&name), intent),
            _ => return reject(&mut stream, "incompatible version").await,
        };
        match intent {
            Intent::Pair => {
                if self.pairing_seconds() == 0 {
                    return reject(&mut stream, "pairing is closed on that device").await;
                }
                if self.gate.lock().unwrap().paused.get(&from).is_some_and(|t| t.elapsed() < COOLDOWN) {
                    return reject(&mut stream, "try again in a moment").await;
                }
                // Aynı anda tek eşleştirme penceresi: istek yağmuruna karşı.
                if self.pairing.swap(true, Ordering::SeqCst) {
                    return reject(&mut stream, "device is busy").await;
                }
                let _busy = Flag(&self.pairing);
                let result = self.answer_pair(stream, peer_fp, name, exporter).await;
                if result.is_err() {
                    self.gate.lock().unwrap().failed(from);
                }
                result
            }
            Intent::Send => {
                let Some(peer) = self.trust.name_of(&peer_fp) else {
                    return reject(&mut stream, "not paired there; unpair, pair again").await;
                };
                wire::write(&mut stream, &Msg::Ready).await?;
                self.receive(stream, peer, peer_fp).await
            }
        }
    }

    async fn receive<S>(self: Arc<Self>, mut stream: S, peer: String, fingerprint: String) -> Result<()>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let files = match timeout(IDLE, wire::read(&mut stream, wire::LARGE)).await?? {
            Msg::Offer { files } => files,
            _ => bail!("unexpected message"),
        };
        // Unpaired since the connection was opened: not even a question.
        if self.trust.name_of(&fingerprint).is_none() {
            return reject(&mut stream, "not paired there; unpair, pair again").await;
        }
        let recent = {
            let mut refused = self.refused.lock().unwrap();
            let times = refused.entry(fingerprint.clone()).or_default();
            times.retain(|t| t.elapsed() < OFFER_MEMORY);
            times.len()
        };
        if recent >= MAX_REFUSED_OFFERS {
            return reject(&mut stream, "try again in a moment").await;
        }
        if files.is_empty() || files.len() > MAX_FILES {
            return reject(&mut stream, "invalid file count").await;
        }
        // Kullanıcıya sormadan önce bütün adları denetle.
        let mut safe = Vec::with_capacity(files.len());
        for f in &files {
            match paths::sanitize(&f.path) {
                Ok(p) => safe.push(p),
                Err(_) => return reject(&mut stream, "unsafe file name").await,
            }
        }
        let total = total_size(&files)?;
        // A paired device cannot bury the user under approval windows.
        if !self.offering.lock().unwrap().insert(fingerprint.clone()) {
            return reject(&mut stream, "a request is already waiting").await;
        }
        let _waiting = Waiting(&self.offering, fingerprint.clone());
        // Kullanıcıya diske gerçekte yazılacak adlar gösterilir.
        let shown: Vec<FileMeta> = files.iter().zip(&safe).map(|(f, p)| FileMeta { path: p.join("/"), ..f.clone() }).collect();

        let id = self.new_id();
        let (reply, answer) = oneshot::channel();
        self.emit(Event::Offer { id, from: peer.clone(), fingerprint: fingerprint.clone(), files: shown, reply });
        let accepted = tokio::select! {
            a = timeout(HUMAN, answer) => matches!(a, Ok(Ok(true))),
            // Onaydan önce gönderen susmalı; veri ya da kapanma = vazgeçti.
            _ = stream.read_u8() => {
                self.remember_refusal(&fingerprint);
                self.emit(Event::Finished { id, peer, incoming: true, files: 0, error: Some("sender cancelled".into()) });
                return Ok(());
            }
        };
        // Unpaired while the question was open: nothing is accepted any more.
        if !accepted || self.trust.name_of(&fingerprint).is_none() {
            self.remember_refusal(&fingerprint);
            self.emit(Event::Finished { id, peer, incoming: true, files: 0, error: Some("declined".into()) });
            return reject(&mut stream, "the receiver declined").await;
        }

        let count = files.len();
        let node = self.clone();
        let p = peer.clone();
        let mut transfers = self.transfers.lock().unwrap();
        // Checked again under the lock: `unpair` removes the trust first and then
        // looks here, so nothing can slip between the two.
        if self.trust.name_of(&fingerprint).is_none() {
            return Ok(());
        }
        let task = tokio::spawn(async move {
            let result = node.save(id, &p, stream, files, safe, total).await;
            node.finish(id, p, true, count, result);
        });
        transfers.insert(id, Transfer { handle: task.abort_handle(), peer, fingerprint, incoming: true });
        Ok(())
    }

    fn remember_refusal(&self, fingerprint: &str) {
        self.refused.lock().unwrap().entry(fingerprint.to_string()).or_default().push(Instant::now());
    }

    async fn save<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        id: u64,
        peer: &str,
        mut stream: S,
        files: Vec<FileMeta>,
        safe: Vec<Vec<String>>,
        total: u64,
    ) -> Result<()> {
        wire::write(&mut stream, &Msg::Accept).await?;
        // Changing the folder in the settings does not split a running transfer.
        let root = self.download_dir();
        let mut progress = Progress::new(self, id, peer.to_string(), true, total);
        let mut buf = vec![0u8; CHUNK];
        // Folder name as sent → folder created for this transfer. Nothing is ever
        // added to a folder that was already there.
        let mut folders: HashMap<String, PathBuf> = HashMap::new();
        for (meta, parts) in files.iter().zip(safe) {
            let (name, dirs) = parts.split_last().context("empty path")?;
            let dir = match dirs.split_first() {
                None => paths::prepare_dir(&root, &[])?,
                Some((top, rest)) => {
                    let base = match folders.get(top) {
                        Some(base) => base.clone(),
                        None => {
                            let base = paths::new_dir(&root, top)?;
                            folders.insert(top.clone(), base.clone());
                            base
                        }
                    };
                    paths::prepare_dir(&base, rest)?
                }
            };
            let temp = dir.join(format!(".pairsend-{}.part", hex::encode(rand::random::<[u8; 8]>())));
            // Created without awaiting: a cancel in between would run the clean-up
            // first and leave the file behind.
            let created = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
            let part = Part(temp);
            let mut file = tokio::fs::File::from_std(created);
            let mut hash = Sha256::new();
            let mut left = meta.size;
            while left > 0 {
                let want = left.min(CHUNK as u64) as usize;
                let n = timeout(IDLE, stream.read(&mut buf[..want])).await??;
                if n == 0 {
                    bail!("connection lost");
                }
                hash.update(&buf[..n]);
                file.write_all(&buf[..n]).await?;
                left -= n as u64;
                progress.add(n as u64, &meta.path);
            }
            let sent = match timeout(IDLE, wire::read(&mut stream, wire::SMALL)).await?? {
                Msg::FileEnd { sha256 } => sha256,
                _ => bail!("unexpected message"),
            };
            if sent != hex::encode(hash.finalize()) {
                wire::write(&mut stream, &Msg::FileAck { ok: false }).await?;
                bail!("integrity check failed: {}", meta.path);
            }
            file.flush().await?;
            file.sync_all().await?;
            let std_file = file.into_std().await;
            // Before the time is set: writing the mark would change it.
            origin::mark(&part.0);
            if let Some(t) = meta.mtime.and_then(|s| UNIX_EPOCH.checked_add(Duration::from_secs(s))) {
                let _ = std_file.set_times(std::fs::FileTimes::new().set_modified(t));
            }
            drop(std_file);
            let path = paths::finalize(&part.0, &dir, name)?;
            self.emit(Event::Saved { id, from: peer.to_string(), path, size: meta.size });
            wire::write(&mut stream, &Msg::FileAck { ok: true }).await?;
        }
        let _ = stream.shutdown().await;
        Ok(())
    }
}

async fn accept_loop(node: Arc<Node>, listener: TcpListener, acceptor: TlsAcceptor, mut stop: oneshot::Receiver<()>) {
    let busy = Arc::new(Mutex::new(HashMap::new()));
    let mut connections = JoinSet::new();
    loop {
        while connections.try_join_next().is_some() {}
        let accepted = tokio::select! {
            _ = &mut stop => break,
            a = listener.accept() => a,
        };
        let Ok((tcp, from)) = accepted else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        if !discovery::is_local(from.ip()) {
            continue;
        }
        let Some(slot) = Slot::take(&busy, from.ip()) else { continue };
        let (node, acceptor) = (node.clone(), acceptor.clone());
        connections.spawn(async move {
            let _slot = slot;
            if let Err(e) = node.handle(tcp, from.ip(), acceptor).await {
                eprintln!("{from}: {e:#}");
            }
        });
    }
    // Close the port, then wait until every open request is gone.
    drop(listener);
    connections.shutdown().await;
}

/// Yarım kalan dosya her durumda (hata, iptal) silinir.
struct Part(PathBuf);
impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// One open connection, counted against its address so that a single machine
/// cannot keep everybody else out.
struct Slot(Arc<Mutex<HashMap<IpAddr, usize>>>, IpAddr);
impl Slot {
    fn take(busy: &Arc<Mutex<HashMap<IpAddr, usize>>>, from: IpAddr) -> Option<Slot> {
        let mut map = busy.lock().unwrap();
        if map.values().sum::<usize>() >= MAX_CONNECTIONS || map.get(&from).copied().unwrap_or(0) >= MAX_PER_ADDRESS {
            return None;
        }
        *map.entry(from).or_insert(0) += 1;
        Some(Slot(busy.clone(), from))
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        let mut map = self.0.lock().unwrap();
        if let Some(n) = map.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                map.remove(&self.1);
            }
        }
    }
}

struct Waiting<'a>(&'a Mutex<HashSet<String>>, String);
impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap().remove(&self.1);
    }
}

struct Flag<'a>(&'a AtomicBool);
impl Drop for Flag<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

struct Progress<'a> {
    node: &'a Node,
    id: u64,
    peer: String,
    incoming: bool,
    done: u64,
    total: u64,
    last: Instant,
}

impl<'a> Progress<'a> {
    fn new(node: &'a Node, id: u64, peer: String, incoming: bool, total: u64) -> Self {
        Self { node, id, peer, incoming, done: 0, total, last: Instant::now() - Duration::from_secs(1) }
    }
    fn add(&mut self, n: u64, file: &str) {
        self.done += n;
        if self.done == self.total || self.last.elapsed() > Duration::from_millis(150) {
            self.last = Instant::now();
            self.node.emit(Event::Progress {
                id: self.id,
                peer: self.peer.clone(),
                incoming: self.incoming,
                file: file.to_string(),
                done: self.done,
                total: self.total,
            });
        }
    }
}

/// El sıkışmadan karşı tarafın parmak izini ve oturuma özgü anahtarı alır.
fn session<D>(conn: &rustls::ConnectionCommon<D>) -> Result<(String, [u8; 32])> {
    let cert = conn.peer_certificates().and_then(|c| c.first()).context("no certificate")?;
    let exporter = conn.export_keying_material([0u8; 32], b"EXPORTER-pairsend-pair", None)?;
    Ok((fingerprint(cert), exporter))
}

fn commitment(nonce: &[u8; 32]) -> String {
    hex::encode(Sha256::new().chain_update(b"pairsend-commit-v1").chain_update(nonce).finalize())
}

fn pair_code(exporter: &[u8; 32], client_fp: &str, server_fp: &str, client_nonce: &[u8; 32], server_nonce: &[u8; 32]) -> String {
    let h = Sha256::new()
        .chain_update(b"pairsend-sas-v1")
        .chain_update(exporter)
        .chain_update(client_fp)
        .chain_update(server_fp)
        .chain_update(client_nonce)
        .chain_update(server_nonce)
        .finalize();
    let n = u64::from_be_bytes(h[..8].try_into().unwrap()) % 1_000_000;
    format!("{:03} {:03}", n / 1000, n % 1000)
}

/// The pairing code hidden among two made-up ones. The side that was asked has to
/// pick the code shown on the other screen, so it cannot be confirmed blindly.
pub fn code_choices(code: &str) -> Vec<String> {
    let mut choices: Vec<String> = Vec::new();
    while choices.len() < 2 {
        let n: u32 = rand::random::<u32>() % 1_000_000;
        let fake = format!("{:03} {:03}", n / 1000, n % 1000);
        if fake != code && !choices.contains(&fake) {
            choices.push(fake);
        }
    }
    choices.insert(rand::random::<u32>() as usize % 3, code.to_string());
    choices
}

fn decode32(s: &str) -> Result<[u8; 32]> {
    hex::decode(s)?.try_into().map_err(|_| anyhow!("invalid value"))
}

fn total_size(files: &[FileMeta]) -> Result<u64> {
    files.iter().try_fold(0u64, |a, f| a.checked_add(f.size)).context("invalid file size")
}

fn expect_ok(m: Msg) -> Result<()> {
    match m {
        Msg::Ready | Msg::Accept => Ok(()),
        Msg::Reject { reason } => bail!("{}", clean_name(&reason)),
        _ => bail!("unexpected response"),
    }
}

async fn reject<W: AsyncWrite + Unpin>(w: &mut W, reason: &str) -> Result<()> {
    wire::write(w, &Msg::Reject { reason: reason.into() }).await?;
    let _ = w.shutdown().await;
    Ok(())
}

/// Seçilen dosya ve klasörleri gönderim listesine çevirir. Sembolik bağlar atlanır.
pub fn collect_items(roots: &[PathBuf]) -> Result<Vec<SendItem>> {
    fn walk(path: &Path, rel: String, depth: usize, out: &mut Vec<SendItem>) -> Result<()> {
        let md = std::fs::metadata(path).with_context(|| format!("could not read: {}", path.display()))?;
        if md.is_dir() {
            if depth > 30 {
                bail!("folders are nested too deeply");
            }
            let mut entries: Vec<_> = std::fs::read_dir(path)?.collect::<std::io::Result<_>>()?;
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                if e.file_type()?.is_symlink() {
                    continue;
                }
                let name = e.file_name().into_string().map_err(|n| anyhow!("unreadable file name: {n:?}"))?;
                walk(&e.path(), format!("{rel}/{name}"), depth + 1, out)?;
            }
        } else if md.is_file() {
            if out.len() >= MAX_FILES {
                bail!("at most {MAX_FILES} files per transfer");
            }
            let mtime = md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs());
            // Linux adlarında geçerli olan '\' güvenlik denetimine takılmasın.
            out.push(SendItem {
                meta: FileMeta { path: rel.replace('\\', "_"), size: md.len(), mtime },
                source: Source::Path(path.to_path_buf()),
            });
        }
        Ok(())
    }
    let mut out = Vec::new();
    for root in roots {
        let name = root.file_name().and_then(|n| n.to_str()).context("invalid file path")?;
        walk(root, name.to_string(), 0, &mut out)?;
    }
    Ok(out)
}
