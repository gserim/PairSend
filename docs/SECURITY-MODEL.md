# Security model

## What is protected

| Threat | Measure |
|---|---|
| Eavesdropping on the network | TLS 1.3 only; there is no unencrypted mode |
| Impersonating a paired device | The paired certificate's fingerprint is pinned |
| Man in the middle during pairing | A code compared on both screens; committed nonce exchange |
| Files from unknown devices | Refused; paired devices need approval for every transfer, unless you switch on quick save (off by default) |
| Writing outside the download folder | File name checks, symbolic links refused |
| Corrupted files | SHA-256 per file; a mismatch is not saved |
| Script injection through file names | `textContent` only, strict CSP |
| Pairing request floods | One request at a time, 10 s pause after a refusal |

## Limits (stated on purpose)

- **No independent security audit.** The tests try the expected attacks; they do not prove
  there are no flaws.
- Security depends on you actually comparing the codes while pairing.
- Anyone on the same network can see your device name and fingerprint ("Visible on network"
  can be turned off).
- An attacker on the same network can block discovery or transfers (but cannot read them).
- The private key is stored unencrypted on disk; whoever has your user account can take it.
- Received files are not virus-scanned, and Windows' "downloaded from the internet" mark
  is not added.
- Installers are not code-signed.
- No post-quantum key exchange.
