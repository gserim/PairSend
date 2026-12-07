# PairSend

**English** · [Türkçe](README.tr.md)

Send files and folders directly between devices on the same Wi-Fi or local network,
**in their original form** (no compression, no re-encoding). No internet, server or account.

Every transfer is encrypted, and only devices you have paired by comparing a 6-digit code
can send to you.

## Status

| Platform | Status |
|---|---|
| Linux | Built; pairing, sending and receiving tested from the interface |
| Windows | Built; **not yet tried on a real Windows machine** |
| macOS | Build configured, not yet run |
| Android | Next step (no APK yet) |
| iOS | Postponed |

The interface is available in English and Turkish.

## Install

Installers are published on this repository's **Releases** page; check them against
`SHA256SUMS.txt`.

**Windows:** run `PairSend_0.1.0_x64-setup.exe`. The program is not code-signed, so if Windows
warns you, choose "More info → Run anyway". If the firewall asks on first start, allow
**private networks** (your Wi-Fi must be set to "Private network" in Windows).

**Linux (Ubuntu 24.04+ / Debian 13+):** `sudo apt install ./PairSend_0.1.0_amd64.deb`
If a firewall is on, allow `53530/tcp` and `53530/udp` from the local network.

## Use

1. Open PairSend on both devices.
2. On one of them press **Pair** next to the other. If **the same 6-digit code** appears on
   both screens, approve on both. This is needed only once per device.
3. Add (or drag in) files, press **Send**, and press **Accept** on the other side.

Received files are saved to `Downloads/PairSend`; existing files are never overwritten.
If a device does not appear, open "Device not showing up?" and pair by IP address.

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
