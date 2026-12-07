//! Command line interface: for headless Linux machines and for testing.

use anyhow::{bail, Context, Result};
use pairsend_core::{collect_items, node::Config, Event, Node, Peer};
use std::{net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

const HELP: &str = "Usage:
  pairsend receive                    wait for files; new devices may pair for 3 minutes
  pairsend devices                    list devices on the network
  pairsend pair <name | ip:port>      pair with a device
  pairsend send <name> <file...>      send to a paired device";

fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|| ".".into())
}

async fn find(node: &Arc<Node>, key: &str) -> Result<Peer> {
    for _ in 0..16 {
        let found: Vec<Peer> = node
            .peers
            .list()
            .into_iter()
            // Paired devices are known by the stored name; they announce none.
            .filter(|p| p.fingerprint.starts_with(key) || node.trust.name_of(&p.fingerprint).unwrap_or_else(|| p.name.clone()) == key)
            .collect();
        match found.len() {
            0 => tokio::time::sleep(Duration::from_millis(500)).await,
            1 => return Ok(found[0].clone()),
            _ => bail!("more than one device matches; type the start of the fingerprint (pairsend devices)"),
        }
    }
    bail!("device not found: {key}")
}

async fn ask(lines: &mut UnboundedReceiver<String>, question: &str) -> bool {
    println!("{question} [y/N]");
    matches!(lines.recv().await.as_deref().map(str::trim), Some("y" | "Y" | "yes"))
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        println!("{HELP}");
        return Ok(());
    };
    if !["receive", "devices", "pair", "send"].contains(&cmd) {
        bail!("{HELP}");
    }
    let env = |k: &str, d: PathBuf| std::env::var_os(k).map(PathBuf::from).unwrap_or(d);
    let name = std::env::var("PAIRSEND_NAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .or_else(|_| std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()))
        .unwrap_or_else(|_| "PairSend CLI".into());
    let (node, mut events) = Node::start(Config {
        config_dir: env("PAIRSEND_DATA", home().join(".pairsend-cli")),
        download_dir: env("PAIRSEND_DOWNLOADS", home().join("Downloads")),
        name,
        port: if cmd == "receive" { 53531 } else { 0 },
        discovery: true,
    })
    .await?;
    // Only a waiting device announces itself on the network.
    node.set_visible(cmd == "receive");

    let (tx, mut lines) = unbounded_channel();
    // A separate thread: tokio's stdin would keep the program from exiting.
    std::thread::spawn(move || {
        for l in std::io::stdin().lines().map_while(std::io::Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });

    match cmd {
        "devices" => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            for p in node.peers.list() {
                let paired = if node.trust.name_of(&p.fingerprint).is_some() { "paired" } else { "" };
                let name = node.trust.name_of(&p.fingerprint).unwrap_or_else(|| p.name.clone());
                let name = if name.is_empty() { "(not open for pairing)".into() } else { name };
                println!("{}  {name}  {:?} {paired}", &p.fingerprint[..8], p.addrs);
            }
            return Ok(());
        }
        "pair" => {
            let key = args.get(1).context(HELP)?.clone();
            let (addrs, expected) = match key.parse::<SocketAddr>() {
                Ok(a) => (vec![a], None),
                Err(_) => {
                    let peer = find(&node, &key).await?;
                    (peer.addrs, Some(peer.fingerprint))
                }
            };
            let n = node.clone();
            tokio::spawn(async move {
                // Errors also arrive as PairEnded; exit here if no connection was ever made.
                if let Err(e) = n.pair(&addrs, expected.as_deref()).await {
                    eprintln!("Error: {e:#}");
                    std::process::exit(1);
                }
            });
        }
        "send" => {
            let peer = find(&node, args.get(1).context(HELP)?).await?;
            let files: Vec<PathBuf> = args[2..].iter().map(|f| std::fs::canonicalize(f).with_context(|| f.clone())).collect::<Result<_>>()?;
            node.start_send(peer.fingerprint, peer.addrs, collect_items(&files)?);
        }
        _ => {
            node.allow_pairing(Duration::from_secs(180));
            println!("Waiting as \"{}\" (port {}). Saving to: {}", node.name(), node.port(), node.download_dir().display());
        }
    }

    while let Some(event) = events.recv().await {
        match event {
            Event::PairRequest { name, code, incoming, reply, .. } => {
                let ok = if incoming {
                    // The code is not printed: it has to be read from the other screen.
                    println!("\"{name}\" wants to pair. Type the 6 digits shown on that device (empty to refuse):");
                    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
                    lines.recv().await.is_some_and(|typed| digits(&typed) == digits(&code))
                } else {
                    ask(&mut lines, &format!("Pairing with \"{name}\". Code: {code}\nDid you enter or select this code on the other device?")).await
                };
                let _ = reply.send(ok);
            }
            Event::PairEnded { name, error, .. } => {
                match &error {
                    None => println!("Paired with \"{name}\"."),
                    Some(e) => println!("Pairing failed: {e}"),
                }
                if cmd == "pair" {
                    std::process::exit(error.is_some() as i32);
                }
            }
            Event::Offer { from, files, reply, .. } => {
                let total: u64 = files.iter().map(|f| f.size).sum();
                let mut listed: Vec<_> = files.iter().collect();
                listed.sort_by_key(|f| !pairsend_core::paths::is_program(&f.path));
                for f in listed.iter().take(20) {
                    println!("  {} ({} bytes)", f.path, f.size);
                }
                if files.iter().any(|f| pairsend_core::paths::is_program(&f.path)) {
                    println!("WARNING: this contains programs or scripts. Accept only if you expect them.");
                }
                let ok = ask(&mut lines, &format!("\"{from}\" is sending {} file(s), {total} bytes. Accept?", files.len())).await;
                let _ = reply.send(ok);
            }
            Event::Saved { path, .. } => println!("\nSaved: {}", path.display()),
            Event::Progress { done, total, .. } => eprint!("\r{}%   ", done * 100 / total.max(1)),
            Event::Finished { files, error, .. } => {
                match &error {
                    None => println!("\nDone: {files} file(s)."),
                    Some(e) => println!("\nTransfer failed: {e}"),
                }
                if cmd == "send" {
                    std::process::exit(error.is_some() as i32);
                }
            }
        }
    }
    Ok(())
}
