# Security model

PairSend assumes that **the network is hostile**: anyone on the same Wi-Fi can listen,
send forged packets and open connections to your device.

## What is protected

| Threat | Measure |
|---|---|
| Eavesdropping on the network | TLS 1.3 only; there is no unencrypted mode |
| Impersonating a paired device | The paired certificate's fingerprint is pinned |
| Man in the middle during pairing | A 6-digit code bound to the TLS session; committed nonce exchange |
| Confirming a code without looking | The device that was asked must pick the right code out of three |
| Pairing requests from strangers | Refused unless you opened pairing (3 minutes, one new device, closed after 20 failed attempts) |
| A forged address answering instead of the chosen device | The announced fingerprint is pinned while pairing |
| Broadcasting who you are | The device name is announced only while pairing is open |
| Files from unknown devices | Refused; paired devices need approval for every transfer, unless you switch on quick save (off by default) |
| Programs slipped in among other files | Known program types are warned about and listed first; quick save never accepts them |
| Accidental approval | The approve buttons work only after the question has been visible for a moment; on Android a tap is ignored where another app's window covers the spot |
| Running a received file unwarned | Marked as downloaded (Windows Mark of the Web, macOS quarantine) |
| Writing outside the download folder | File name checks, symbolic links refused |
| Planting files in an existing folder or replacing a file | Received folders are always new; nothing is overwritten |
| Corrupted files | SHA-256 per file; a mismatch is not saved |
| Script injection through file names | `textContent` only, strict CSP |
| One machine blocking or pestering you | Limits per address; one waiting request per paired device, and a pause after repeated refusals; forged addresses are tried in parallel |
| A lost or untrusted paired device | "Unpair" also stops its running and waiting transfers |
| Known flaws in libraries | The build is checked with `cargo audit` and `npm audit`; no release if one is found |
| Tampered downloads | SHA-256 sums and a signed build record (below) |

## Checking a download

Releases built from version 0.3.0 on carry a signed record of the commit and workflow that
produced each file. With the [GitHub CLI](https://cli.github.com):

```
gh attestation verify PairSend_0.3.0_x64-setup.exe --repo gserim/PairSend
```

## Limits (stated on purpose)

- **No independent security audit.** The tests try the expected attacks; they do not prove
  there are no flaws.
- Security depends on you picking the code that is really on the other screen, and pairing
  only your own devices (or people you trust).
- Anyone on the same network can see that a PairSend device is there, with its fingerprint,
  which does not change ("Visible on network" can be turned off).
- An attacker on the same network can still block discovery, pairing or transfers (but cannot read
  them), for example by posing as many machines at once.
- The program warning goes by the file name. Archives are not looked into: quick save accepts a
  zip file that contains a program.
- The side that started a pairing has only a yes/no button. If you confirm without having selected
  its code on the other device, someone in the middle can get paired with it.
- "Stop" under Settings lasts until the app is started again.
- The private key is stored unencrypted on disk; malware or anyone using your account can take it.
- Received files are not virus-scanned. The "downloaded" mark cannot be stored on every file
  system, and Linux and Android have no such mark.
- Installers are not signed by a recognised publisher.
- No post-quantum key exchange.
