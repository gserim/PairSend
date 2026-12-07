//! Mesaj biçimi: 4 bayt uzunluk (big-endian) + JSON. Dosya içeriği ham bayt olarak akar.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const VERSION: u32 = 1;
/// Kimliği doğrulanmamış karşı taraftan kabul edilen en büyük mesaj.
pub const SMALL: u32 = 4 * 1024;
/// Dosya listesi için sınır (yalnızca eşleşmiş cihazlardan okunur).
pub const LARGE: u32 = 8 * 1024 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct FileMeta {
    /// '/' ile ayrılmış göreli yol.
    pub path: String,
    pub size: u64,
    /// Değiştirilme zamanı (Unix saniyesi).
    pub mtime: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum Intent {
    Pair,
    Send,
}

#[derive(Serialize, Deserialize, Debug)]
pub enum Msg {
    Hello { version: u32, name: String, intent: Intent },
    PairCommit { commit: String },
    PairNonce { nonce: String, name: String },
    PairReveal { nonce: String },
    PairConfirm { ok: bool },
    Ready,
    Offer { files: Vec<FileMeta> },
    Accept,
    Reject { reason: String },
    FileEnd { sha256: String },
    FileAck { ok: bool },
}

pub async fn write<W: AsyncWrite + Unpin>(w: &mut W, msg: &Msg) -> Result<()> {
    let body = serde_json::to_vec(msg)?;
    if body.len() > LARGE as usize {
        bail!("mesaj çok büyük (tek seferde daha az dosya gönderin)");
    }
    w.write_all(&(body.len() as u32).to_be_bytes()).await?;
    w.write_all(&body).await?;
    w.flush().await?;
    Ok(())
}

pub async fn read<R: AsyncRead + Unpin>(r: &mut R, limit: u32) -> Result<Msg> {
    let len = r.read_u32().await?;
    if len > limit {
        bail!("mesaj sınırı aşıldı");
    }
    let mut body = vec![0; len as usize];
    r.read_exact(&mut body).await?;
    Ok(serde_json::from_slice(&body)?)
}
