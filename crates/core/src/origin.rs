//! Marks received files as coming from outside, so that the system can warn before
//! running one (Windows "Mark of the Web", macOS quarantine). Best effort: some file
//! systems (FAT, network shares) cannot store the mark.

use std::path::Path;

pub fn mark(path: &Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        // Zone 3 = the internet.
        let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(target_os = "macos")]
    {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = xattr::set(path, "com.apple.quarantine", format!("0081;{now:08x};PairSend;").as_bytes());
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = path;
}
