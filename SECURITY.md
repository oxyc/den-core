# Security policy

## Reporting a vulnerability

Report it privately through GitHub's security advisories: on this repository, open **Security › Report a
vulnerability** (<https://github.com/oxyc/den-core/security/advisories/new>). Please do not open a public issue,
pull request or discussion for it.

Say which operation or crate is affected, what an attacker gains, and how to reproduce it; a failing test or an
`evaluate` request is ideal. Den is maintained by one person, so allow a few days for a first reply. Fixes land on
`main` and reach the clients through their next vendored build.

## Scope

den-core is a pure library: no network, storage, clocks or credentials of its own. It runs inside the Den clients
(the Apple apps through the native binding, Den Web through WASM) and in den-hearth. In scope:

- **Cryptography it implements**: the recovery code's format, Argon2id and HKDF derivation, and the assistant
  requests' signing, sealing (HPKE, X-Wing) and grant-key wrap in `crates/den-assistant`. Anything that lets a
  party without the key read, forge or replay what these protect, or that departs from the
  [den-spec](https://github.com/oxyc/den-spec) format in a way that weakens it.
- **Untrusted input**: a library row, merge input, store file (`crates/den-store`) or JSON request that makes an
  operation panic, read out of bounds, or take time or memory out of proportion to its size. Clients pass it data
  that arrived from the network.
- **Merge and policy rules** that let one device's input silently overwrite or drop another's data in a way the
  spec forbids.
- **Build artifacts**: a vendored package whose `SOURCE.json` hashes do not match what the source builds.

## Out of scope

- How a client stores keys or decrypted data: that is the client's code, not this library's.
- Flaws in a specification itself (report those to den-spec) or in a dependency (report upstream, and tell us if
  den-core is affected).
