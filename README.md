# PairSend

**English** · [Türkçe](README.tr.md)

Send files and folders directly between devices on the same Wi-Fi or local network,
**in their original form** (no compression, no re-encoding). No internet, server or account.

Every transfer is encrypted, and only devices you have paired using a 6-digit code can send
to you.

## Status

| Platform | Status |
|---|---|
| Linux | Built; pairing, sending and receiving tested from the interface |
| Windows | Built by GitHub; early testing |
| macOS | Build configured, not yet run |
| Android 7+ | APK built by GitHub; early testing |
| iOS | Postponed |

The interface is available in English and Turkish.

## Install

Installers are published on this repository's **Releases** page; check them against
`SHA256SUMS.txt`.

**Windows:** run `PairSend_0.3.0_x64-setup.exe`. The program is not code-signed, so if Windows
warns you, choose "More info → Run anyway". If the firewall asks on first start, allow
**private networks** (your Wi-Fi must be set to "Private network" in Windows).

**Android:** download `PairSend_0.3.0_android.apk` on the phone, open it and allow installation
from that source. On Android 17 or newer, allow the local network permission when asked.
Keep the app open while transferring. Test builds are signed with a one-off key:
remove the old version before installing a newer one.

**Linux (Ubuntu 22.04+):** `sudo apt install ./PairSend_0.3.0_amd64.deb`
If a firewall is on, allow `53530/tcp` and `53530/udp` from the local network.

## Use

1. Open PairSend on both devices.
2. On the first press **Let a new device pair with this one**. On the second press **Pair**
   next to it: it shows a 6-digit code. Select that code on the first device, then confirm on
   the second. This is needed only once per device.
3. Add (or drag in) files, press **Send**, and press **Accept** on the other side.

Received files are saved straight to your `Downloads` folder (on Android `Download`); existing
files are never overwritten, and a received folder is always a new one. On Android only files can be picked for sending, not whole folders.
If a device does not appear, open "Device not showing up?" and pair by IP address.

## Screens

- **History:** received files with picture previews; open, show in folder, remove from the list.
  On Android, open the files with the phone's Files app.
- **Info:** this device's name, IP address, port and identity.
- **Settings:** theme, color, language, animations; always on top, tray and start at sign-in
  (computers); quick save, save folder, auto finish, history; server, visibility, device name
  and port.

Every transfer asks for approval. **Quick save** (off by default) removes that question for
pictures, media, documents and archives, from all paired devices or only the ones you mark
with ★. Programs and other files are always asked about.

**On public Wi-Fi** (café, hotel, school): do not open pairing there, and press **Stop** under
Settings → Network when you are not transferring.

## Build

```
cargo test                 # core and security tests
cd app && npm ci
npm run tauri build        # installer for the system you are on
```

- `crates/core` — protocol, encryption, transfer
- `crates/cli` — command line version (`pairsend receive`, `pairsend pair`, `pairsend send`)
- `app` — desktop interface (Tauri 2)

Details: [security model](docs/SECURITY-MODEL.md), [protocol](docs/PROTOCOL.md)

PairSend has **not had an independent security audit**.

## License

[MIT](LICENSE) © 2026 gserim. Use, modify and distribute it freely; you must keep the
copyright and license notice.
