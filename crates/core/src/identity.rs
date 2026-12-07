//! Cihaz kimliği: ilk açılışta üretilen, cihazdan hiç çıkmayan anahtar ve sertifika.

use anyhow::{Context, Result};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

pub struct Identity {
    cert: Vec<u8>,
    key: Vec<u8>,
    /// Sertifikanın SHA-256 özeti (hex). Cihazın değişmez kimliği.
    pub fingerprint: String,
}

pub fn fingerprint(cert: &[u8]) -> String {
    hex::encode(Sha256::digest(cert))
}

impl Identity {
    pub fn load_or_create(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        // Anahtar ve sertifika tek dosyada: yarım kalmış bir çift oluşamaz.
        let path = dir.join("identity.json");
        let (cert, key) = if path.exists() {
            let (c, k): (String, String) = serde_json::from_slice(&fs::read(&path)?)
                .context("identity file is corrupted (identity.json)")?;
            (hex::decode(c)?, hex::decode(k)?)
        } else {
            let made = rcgen::generate_simple_self_signed(vec!["pairsend".to_string()])?;
            let cert = made.cert.der().to_vec();
            let key = made.signing_key.serialize_der();
            let json = serde_json::to_vec(&(hex::encode(&cert), hex::encode(&key)))?;
            write_private(&path, &json)?;
            (cert, key)
        };
        let fingerprint = fingerprint(&cert);
        Ok(Self { cert, key, fingerprint })
    }

    pub(crate) fn chain(&self) -> Vec<CertificateDer<'static>> {
        vec![CertificateDer::from(self.cert.clone())]
    }

    pub(crate) fn private_key(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key.clone()))
    }
}

/// Yalnızca sahibinin okuyabileceği (Unix'te 0600) dosyayı atomik olarak yazar.
pub(crate) fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)?;
    Ok(())
}
