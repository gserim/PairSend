# Protocol (version 1)

## Discovery
UDP 53530; multicast `239.255.53.53` and subnet broadcast, every 2 seconds:
`{"app":"pairsend1","name","port","fingerprint"}`. Not authenticated; only an address hint.
`name` is empty unless the device is open for pairing.

## Connection
TLS 1.3 over TCP (default 53530), self-signed certificates on both sides.
Identity = SHA-256(certificate). Message = 4-byte big-endian length + JSON.

## Pairing
`I` is the initiator, `R` the responder. `R` answers `Reject` unless its user has opened pairing.
`I` pins `fpR` when the device was picked from the discovery list.

1. I→R `Hello{intent: Pair}`, `PairCommit{H("pairsend-commit-v1" ‖ ni)}`
2. R→I `PairNonce{nr}`
3. I→R `PairReveal{ni}` (R checks the commitment)
4. Code = H("pairsend-sas-v1" ‖ TLS exporter ‖ fpI ‖ fpR ‖ ni ‖ nr) mod 10⁶
5. Both send `PairConfirm`; if both approve, the fingerprints are stored. `I` shows the code;
   `R` has to pick it out of three.

## Transfer
`Hello{Send}` → `Ready` → `Offer{files}` → `Accept`/`Reject`, then for each file:
raw bytes → `FileEnd{sha256}` → `FileAck`.

Limits: 10,000 files per transfer, folder depth 32, one unanswered offer per device,
6 unfinished connections per address (64 in all). A failed pairing pauses that address for
10 s; 20 failures close pairing. Three refused offers within a minute pause that device.
