//! Yerel ağda cihaz bulma (UDP). Bu duyurular DOĞRULANMAZ ve yalnızca "şu adreste
//! olabilir" ipucudur. Kimlik her zaman TLS parmak iziyle kanıtlanır.

use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, SockRef, Socket, Type};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::net::UdpSocket;

pub const PORT: u16 = 53530;
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 53, 53);
const TTL: Duration = Duration::from_secs(10);
const MAX_PEERS: usize = 128;
const MAX_ADDRS: usize = 16;
const MAX_PORTS_PER_IP: usize = 2;

#[derive(Serialize, Deserialize)]
struct Announce {
    app: String,
    name: String,
    port: u16,
    fingerprint: String,
}

#[derive(Clone, Serialize)]
pub struct Peer {
    pub fingerprint: String,
    /// Empty while the device is not open for pairing.
    pub name: String,
    pub addrs: Vec<SocketAddr>,
}

struct Entry {
    /// When each address last announced itself, and under which name.
    addrs: HashMap<SocketAddr, (Instant, String)>,
}

impl Entry {
    /// The most recently announced name. An announcement without one does not hide
    /// the name another address gives.
    fn name(&self) -> String {
        let named = self.addrs.values().filter(|(_, name)| !name.is_empty());
        named.max_by_key(|(t, _)| *t).map(|(_, name)| name.clone()).unwrap_or_default()
    }
}

#[derive(Default)]
pub struct Peers(Mutex<HashMap<String, Entry>>);

impl Peers {
    fn seen(&self, fp: String, name: String, addr: SocketAddr, trusted: bool) {
        let mut map = self.0.lock().unwrap();
        prune(&mut map);
        // Sahte duyuru seli eşleşmiş cihazları listeden dışlayamasın.
        if !map.contains_key(&fp) && map.len() >= MAX_PEERS && !trusted {
            return;
        }
        let e = map.entry(fp).or_insert_with(|| Entry { addrs: HashMap::new() });
        // One machine can only ever push out its own addresses, not the real device's.
        if !e.addrs.contains_key(&addr) {
            let same_ip = e.addrs.keys().filter(|a| a.ip() == addr.ip()).count();
            let own_only = same_ip >= MAX_PORTS_PER_IP;
            if own_only || e.addrs.len() >= MAX_ADDRS {
                let oldest = e
                    .addrs
                    .iter()
                    .filter(|(a, _)| !own_only || a.ip() == addr.ip())
                    .min_by_key(|(_, (t, _))| *t)
                    .map(|(a, _)| *a);
                if let Some(oldest) = oldest {
                    e.addrs.remove(&oldest);
                }
            }
        }
        e.addrs.insert(addr, (Instant::now(), name));
    }

    pub fn list(&self) -> Vec<Peer> {
        let mut map = self.0.lock().unwrap();
        prune(&mut map);
        let mut out: Vec<Peer> = map
            .iter()
            .map(|(fp, e)| Peer {
                fingerprint: fp.clone(),
                name: e.name(),
                addrs: e.addrs.keys().copied().collect(),
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.fingerprint.cmp(&b.fingerprint)));
        out
    }
}

fn prune(map: &mut HashMap<String, Entry>) {
    map.retain(|_, e| {
        e.addrs.retain(|_, (t, _)| t.elapsed() < TTL);
        !e.addrs.is_empty()
    });
}

fn open() -> std::io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    s.set_broadcast(true)?;
    s.set_nonblocking(true)?;
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    UdpSocket::from_std(s.into())
}

/// (arayüz adresi, yayın adresi). Sanal ağ kartları yüzünden hepsine ayrı gönderilir.
fn interfaces() -> Vec<(Ipv4Addr, Option<Ipv4Addr>)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(a) => Some((a.ip, a.broadcast)),
            _ => None,
        })
        .collect()
}

pub(crate) async fn run(node: std::sync::Arc<crate::Node>) -> std::io::Result<()> {
    let sock = open()?;
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    let mut buf = [0u8; 1024];
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let ifs = interfaces();
                for (ip, _) in &ifs {
                    // Zaten üyeyse hata verir; ağ değişince yeni arayüzlere katılır.
                    let _ = sock.join_multicast_v4(GROUP, *ip);
                }
                // Opening pairing is an explicit wish to be found, even when hidden.
                if !node.running() || (!node.visible() && node.pairing_seconds() == 0) { continue; }
                let msg = serde_json::to_vec(&Announce {
                    app: "pairsend1".into(),
                    // Strangers on the network see no name unless pairing is open.
                    name: if node.pairing_seconds() > 0 { node.name() } else { String::new() },
                    port: node.port(),
                    fingerprint: node.fingerprint().to_string(),
                }).unwrap_or_default();
                for (ip, broadcast) in ifs {
                    if SockRef::from(&sock).set_multicast_if_v4(&ip).is_ok() {
                        let _ = sock.send_to(&msg, (GROUP, PORT)).await;
                    }
                    if let Some(b) = broadcast {
                        let _ = sock.send_to(&msg, (b, PORT)).await;
                    }
                }
            }
            r = sock.recv_from(&mut buf) => {
                let Ok((n, from)) = r else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                let Ok(a) = serde_json::from_slice::<Announce>(&buf[..n]) else { continue };
                if a.app != "pairsend1" || a.port == 0 || a.fingerprint == node.fingerprint()
                    || a.fingerprint.len() != 64
                    || !a.fingerprint.bytes().all(|c| c.is_ascii_hexdigit())
                    || !is_local(from.ip())
                { continue; }
                let trusted = node.trust.name_of(&a.fingerprint).is_some();
                let name = if a.name.is_empty() { a.name } else { crate::node::clean_name(&a.name) };
                node.peers.seen(a.fingerprint, name, SocketAddr::new(from.ip(), a.port), trusted);
            }
        }
    }
}

/// Yalnızca yerel ağ adresleri (özel, bağlantı-yerel, CGNAT/Tailscale, geri döngü)
/// ya da bir ağ kartımızla aynı alt ağda olanlar.
pub fn is_local(ip: IpAddr) -> bool {
    private(ip) || same_subnet(ip)
}

fn same_subnet(ip: IpAddr) -> bool {
    let IpAddr::V4(peer) = ip else { return false };
    if_addrs::get_if_addrs().unwrap_or_default().into_iter().any(|i| match i.addr {
        if_addrs::IfAddr::V4(a) => {
            let mask = u32::from(a.netmask);
            // /16'dan geniş maskeler "yerel" sayılmaz.
            mask >= 0xffff_0000 && u32::from(a.ip) & mask == u32::from(peer) & mask
        }
        _ => false,
    })
}

fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            v.is_private() || v.is_loopback() || v.is_link_local() || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(m) => private(IpAddr::V4(m)),
            None => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_machine_cannot_push_out_the_real_address_or_hide_the_name() {
        let peers = Peers::default();
        let real: SocketAddr = "192.168.1.5:53530".parse().unwrap();
        peers.seen("fp".into(), "Phone".into(), real, false);
        for port in 1000..1100 {
            peers.seen("fp".into(), String::new(), SocketAddr::new("192.168.1.66".parse().unwrap(), port), false);
        }
        let list = peers.list();
        assert_eq!(list[0].name, "Phone");
        assert!(list[0].addrs.contains(&real));
        assert_eq!(list[0].addrs.len(), 1 + MAX_PORTS_PER_IP);
    }
}
