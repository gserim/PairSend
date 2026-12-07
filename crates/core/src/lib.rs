//! PairSend çekirdeği: yerel ağda eşleştirilmiş cihazlar arasında güvenli dosya aktarımı.
//! Protokol açıklaması: docs/PROTOCOL.md

pub mod discovery;
pub mod identity;
pub mod node;
pub mod origin;
pub mod paths;
pub mod tls;
pub mod trust;
pub mod wire;

pub use discovery::Peer;
pub use node::{collect_items, Event, Node, SendItem, Source};
