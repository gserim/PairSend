//! Komut satırı: arayüzsüz Linux sunucuları ve deneme için.

use aktar_core::{collect_items, node::Config, Event, Node, Peer};
use anyhow::{bail, Context, Result};
use std::{net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

const HELP: &str = "Kullanım:
  aktar al                         dosya ve eşleşme isteklerini bekle
  aktar cihazlar                   ağdaki cihazları listele
  aktar esles <ad | ip:port>       cihazla eşleş
  aktar gonder <ad> <dosya...>     eşleşmiş cihaza gönder";

fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|| ".".into())
}

async fn find(node: &Arc<Node>, key: &str) -> Result<Peer> {
    for _ in 0..16 {
        let found: Vec<Peer> = node.peers.list().into_iter().filter(|p| p.name == key || p.fingerprint.starts_with(key)).collect();
        match found.len() {
            0 => tokio::time::sleep(Duration::from_millis(500)).await,
            1 => return Ok(found[0].clone()),
            _ => bail!("birden fazla cihaz eşleşti; parmak izinin başını yazın (aktar cihazlar)"),
        }
    }
    bail!("cihaz bulunamadı: {key}")
}

async fn ask(lines: &mut UnboundedReceiver<String>, question: &str) -> bool {
    println!("{question} [e/H]");
    matches!(lines.recv().await.as_deref().map(str::trim), Some("e" | "E" | "evet"))
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        println!("{HELP}");
        return Ok(());
    };
    if !["al", "cihazlar", "esles", "gonder"].contains(&cmd) {
        bail!("{HELP}");
    }
    let env = |k: &str, d: PathBuf| std::env::var_os(k).map(PathBuf::from).unwrap_or(d);
    let name = std::env::var("AKTAR_AD")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .or_else(|_| std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()))
        .unwrap_or_else(|_| "Aktar CLI".into());
    let (node, mut events) = Node::start(Config {
        config_dir: env("AKTAR_VERI", home().join(".aktar-cli")),
        download_dir: env("AKTAR_INDIR", home().join("Downloads").join("Aktar")),
        name,
        port: if cmd == "al" { 53531 } else { 0 },
        discovery: true,
    })
    .await?;
    // Yalnızca bekleyen cihaz ağda kendini duyurur.
    node.set_visible(cmd == "al");

    let (tx, mut lines) = unbounded_channel();
    // Ayrı iş parçacığı: tokio'nun stdin'i programın kapanmasını engeller.
    std::thread::spawn(move || {
        for l in std::io::stdin().lines().map_while(std::io::Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });

    match cmd {
        "cihazlar" => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            for p in node.peers.list() {
                let paired = if node.trust.name_of(&p.fingerprint).is_some() { "eşleşmiş" } else { "" };
                println!("{}  {}  {:?} {paired}", &p.fingerprint[..8], p.name, p.addrs);
            }
            return Ok(());
        }
        "esles" => {
            let key = args.get(1).context(HELP)?.clone();
            let addrs = match key.parse::<SocketAddr>() {
                Ok(a) => vec![a],
                Err(_) => find(&node, &key).await?.addrs,
            };
            let n = node.clone();
            tokio::spawn(async move {
                // Hata PairEnded olayıyla da gelir; bağlantı hiç kurulamazsa buradan çık.
                if let Err(e) = n.pair(&addrs).await {
                    eprintln!("Hata: {e:#}");
                    std::process::exit(1);
                }
            });
        }
        "gonder" => {
            let peer = find(&node, args.get(1).context(HELP)?).await?;
            let files: Vec<PathBuf> = args[2..].iter().map(|f| std::fs::canonicalize(f).with_context(|| f.clone())).collect::<Result<_>>()?;
            node.start_send(peer.fingerprint, peer.addrs, collect_items(&files)?);
        }
        _ => println!("\"{}\" olarak bekleniyor (port {}). Kayıt klasörü: {}", node.name(), node.port(), node.download_dir().display()),
    }

    while let Some(event) = events.recv().await {
        match event {
            Event::PairRequest { name, code, reply, .. } => {
                let ok = ask(&mut lines, &format!("\"{name}\" ile eşleşme. Kod: {code}\nİki ekrandaki kod AYNI mı?")).await;
                let _ = reply.send(ok);
            }
            Event::PairEnded { name, error, .. } => {
                match &error {
                    None => println!("\"{name}\" ile eşleşildi."),
                    Some(e) => println!("Eşleşme olmadı: {e}"),
                }
                if cmd == "esles" {
                    std::process::exit(error.is_some() as i32);
                }
            }
            Event::Offer { from, files, reply, .. } => {
                let total: u64 = files.iter().map(|f| f.size).sum();
                for f in files.iter().take(20) {
                    println!("  {} ({} bayt)", f.path, f.size);
                }
                let ok = ask(&mut lines, &format!("\"{from}\" {} dosya ({total} bayt) gönderiyor. Kabul?", files.len())).await;
                let _ = reply.send(ok);
            }
            Event::Progress { done, total, .. } => eprint!("\r%{}   ", done * 100 / total.max(1)),
            Event::Finished { files, error, .. } => {
                match &error {
                    None => println!("\nTamamlandı: {files} dosya."),
                    Some(e) => println!("\nAktarım olmadı: {e}"),
                }
                if cmd == "gonder" {
                    std::process::exit(error.is_some() as i32);
                }
            }
        }
    }
    Ok(())
}
