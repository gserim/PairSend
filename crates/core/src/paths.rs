//! Karşıdan gelen dosya adlarına asla güvenilmez.

use anyhow::{bail, Result};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

const MAX_DEPTH: usize = 32;
const MAX_COMPONENT_BYTES: usize = 200;

/// Göreli yolu güvenli parçalara ayırır. Klasörden çıkma girişimleri tümden
/// reddedilir; yalnızca bazı sistemlerde geçersiz olan karakterler '_' yapılır.
pub fn sanitize(rel: &str) -> Result<Vec<String>> {
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.len() > MAX_DEPTH {
        bail!("folders are nested too deeply");
    }
    parts.into_iter().map(component).collect()
}

fn component(c: &str) -> Result<String> {
    // Boş parça: mutlak yol ("/etc/..") ya da çift ayraç.
    if c.is_empty() || c == "." || c == ".." || c.contains('\\') || c.contains('\0') {
        bail!("unsafe file path: {c:?}");
    }
    let mut s: String = c
        .chars()
        .map(|ch| {
            // Yön değiştirme karakterleri (U+202E vb.) ".exe" gibi uzantıları gizleyebilir.
            let bidi = matches!(ch, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
            if ch.is_control() || bidi || "<>:\"|?*".contains(ch) { '_' } else { ch }
        })
        .collect();
    // Windows sondaki nokta ve boşlukları sessizce siler.
    while s.ends_with('.') || s.ends_with(' ') {
        s.pop();
        if s.is_empty() {
            return Ok("_".into());
        }
    }
    let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || (stem.chars().count() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.chars().last().is_some_and(|d| "123456789¹²³".contains(d)));
    if reserved {
        s.insert(0, '_');
    }
    Ok(shorten(s))
}

fn shorten(s: String) -> String {
    if s.len() <= MAX_COMPONENT_BYTES {
        return s;
    }
    let ext = match s.rfind('.') {
        Some(i) if s.len() - i <= 16 => s[i..].to_string(),
        _ => String::new(),
    };
    let mut end = MAX_COMPONENT_BYTES - ext.len();
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{}", &s[..end], ext)
}

/// `root` altında hedef klasörü oluşturur; yol üzerindeki sembolik bağları reddeder.
pub fn prepare_dir(root: &Path, dirs: &[String]) -> Result<PathBuf> {
    fs::create_dir_all(root)?;
    let mut p = root.to_path_buf();
    for d in dirs {
        p.push(d);
        match fs::create_dir(&p) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                if !fs::symlink_metadata(&p)?.is_dir() {
                    bail!("destination is not a folder: {}", p.display());
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(p)
}

fn numbered(name: &str, n: u32) -> String {
    if n == 0 {
        return name.to_string();
    }
    match name.rfind('.') {
        Some(i) if i > 0 => format!("{} ({n}){}", &name[..i], &name[i..]),
        _ => format!("{name} ({n})"),
    }
}

/// Geçici dosyayı son adına taşır. Var olan hiçbir dosyanın üzerine yazmaz.
pub fn finalize(part: &Path, dir: &Path, name: &str) -> Result<PathBuf> {
    for n in 0..10_000 {
        let target = dir.join(numbered(name, n));
        // hard_link hedef varsa başarısız olur: atomik ve üzerine yazmaz.
        match fs::hard_link(part, &target) {
            Ok(()) => {
                fs::remove_file(part)?;
                return Ok(target);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(_) => {
                // Sabit bağ desteklemeyen dosya sistemleri (FAT, Android depolaması):
                // önce adı ayır, sonra üzerine taşı.
                match fs::OpenOptions::new().write(true).create_new(true).open(&target) {
                    Ok(_) => {
                        if let Err(e) = fs::rename(part, &target) {
                            let _ = fs::remove_file(&target);
                            return Err(e.into());
                        }
                        return Ok(target);
                    }
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
    bail!("no free file name found")
}
