# den-core

Den is a film and series app for Apple TV, iPhone, iPad, the browser and smart TVs. It is a client for your own
Stremio-compatible sources: Den ships no content and no sources, and plays only from the addons you configure.
**den-core is the rules Den's clients share**, in Rust: how library rows merge, how clock stamps and tracker events
are issued, the recovery code and the assistant crypto. The Apple apps load it as a native library and Den Web as
WASM, so a rule fixed here is fixed for every client at once.

| Repository | What it is |
|---|---|
| [den-edge](https://github.com/oxyc/den-edge) | Den Web (browser and smart-TV app) and the relay that syncs a household's encrypted library |
| [den-hearth](https://github.com/oxyc/den-hearth) | the self-hosted media node: streams from your addons, trailers, subtitles, remux |
| [den-atlas](https://github.com/oxyc/den-atlas) | the dataset addon: search, browse rows and "more like this" |
| [den-dataset](https://github.com/oxyc/den-dataset) | builds the discovery dataset den-atlas serves |
| **den-core** (this one) | the shared library and sync rules, in Rust, for the Apple apps and Den Web |
| [den-spec](https://github.com/oxyc/den-spec) | the wire formats and test vectors the others are held to |
| [den-mcp](https://github.com/oxyc/den-mcp) | the MCP server that lets an assistant search Den and, with consent, queue library changes |

To work on it, see [CONTRIBUTING.md](CONTRIBUTING.md); to report a vulnerability, [SECURITY.md](SECURITY.md).

## What is inside

Shared, pure Den policy. Not an Atlas addon, relay, daemon, or sync worker.

`crates/den-sync` owns wire-v2 merges, logical-clock issuance, explicit action capture, event-to-command
translation and supersession, neutral Hearth job/source projections, and the recovery code's
format, check characters and Argon2id/HKDF derivation (den-spec `wire/recovery-code.md`). Every binding
calls the same versioned JSON API. Invalid input is an error, never an empty state or an acknowledgement.

Apple and browser builds contain only provider-neutral job/source operations and genuine playback facts.
`crates/den-provider-policy` holds the retired library-v4 queue's provider polling, ranking, racing, reannounce and
queue cap policy for Hearth, together with deterministic one-time conversion to Hearth jobs v1. It depends on
`den-sync`; no binding depends on it. Clients retain encryption, SQLite/browser storage, receipts and UI; Hearth
owns source execution and scheduling after the coordinated cutover.

## Packages and builds

Rust 1.95.0, UniFFI 0.33.0, wasm-bindgen/CLI 0.2.130, Binaryen version 133, and Node 24; dependency resolution is
pinned in Cargo.lock (UniFFI and wasm-bindgen are the versions recorded in each package's `SOURCE.json`; the
wasm-bindgen CLI must match the crate). On macOS with Xcode, install Rust targets `aarch64-apple-darwin`, `aarch64-apple-tvos`,
`aarch64-apple-tvos-sim`, `aarch64-apple-ios`, `aarch64-apple-ios-sim`, and `wasm32-unknown-unknown`.
Install `wasm-bindgen-cli --version 0.2.130 --locked`, run `npm ci`, and put Binaryen `version_133`'s `wasm-opt`
and `wasm2js` in `.tools/bin` (with its shared library in `.tools/lib` where required), then run:

```sh
cargo test --locked --workspace
bash scripts/build-bindings.sh
```

After a WASM build, `node bench/season-projection.mjs` compares repeated `episode_state_v4` calls with the bounded
`season_state_v4` operation on identical 24- and 100-episode fixtures. It reports first-journey and warmed CPU,
calls, and serialized bytes. `cargo test --locked -p den-sync --test season_projection_memory -- --nocapture`
records native allocated-byte and peak-heap evidence for the same boundary change.

The Swift package contains a generated UniFFI wrapper and an XCFramework for ARM64 macOS, Apple TV and
iOS (device and simulators). Intel hosts/simulators are not packaged. The web module loads its separate WASM
asynchronously with `initialize()`, which concurrent callers share and can retry after failure. Call it before
the synchronous `evaluate()` API. Browsers can preload on idle and await readiness before actions or merges.
The assistant ops (den-spec `wire/assistant-v1.md`) are a second module, `assistant.js`
(`initializeAssistant()`, `evaluateAssistant()`), so their crypto loads only where it is used; `evaluate()` answers
`assistant_module` for one of them. The native binding stays one artifact with every op.
Production CSP must allow `'wasm-unsafe-eval'`, not general JS eval. Offline use requires the binary to be
available in the browser cache or already initialized; there is no embedded fallback.

`bash scripts/build-bindings.sh --vendor` mechanically copies packages into the client checkouts beside this one
(by default `../den/Vendor/DenCore` for the Apple apps and `../den-edge/web/src/vendor/den-core` for Den Web; set
`DEN_NATIVE_VENDOR`, `DEN_WEB_VENDOR` and `DEN_TIZEN3_VENDOR` to put them elsewhere).
**Client builds use those checked-in artifacts, not a sibling checkout, Rust installation, or CDN.**
Each package's `SOURCE.json` pins source/dependency hashes, tool versions, every artifact hash, and
(`cargoFeatures`) the workspace crates each build linked with the Cargo features they resolved. Each package also
carries `THIRD-PARTY-LICENSES.md`, the crates compiled into the client artifacts and their licence texts;
regenerate it with `node scripts/third-party-licenses.mjs` after a dependency change.
Regenerate both packages together; do not hand-edit generated policy or bindings. Native binary debug
symbols are stripped in packaging; original build outputs remain under `target`.

## Rebuilding the vendored artifacts

Clients check in what this repo builds, so after a change that reaches a binding, rebuild and vendor it:

1. Install the tools above, with the client checkouts you are updating beside this one (or the `DEN_*_VENDOR`
   variables pointing at their vendor directories).
2. `bash scripts/build-bindings.sh --vendor` builds the native and WASM packages, copies them into the clients'
   vendor directories and runs the clean-room check, `node scripts/test-vendor.mjs`.
3. Commit the result in each client, naming the den-core commit it came from. Regenerate both packages together;
   a package's `SOURCE.json` records the source digest it was built from.

A [release](#releases) holds the same packages, built by CI, so a client can take them without a local build.

## Releases

The workspace has one version, `version` under `[workspace.package]` in `Cargo.toml` (nothing is published to
crates.io). The older `den-sync-v*`, `den-store-v*` and `den-assistant-v*` tags predate it and are not releases.

To cut a release, bump that version in a pull request (`cargo update --workspace` refreshes `Cargo.lock`), merge it,
and push a matching tag from main:

```sh
git tag vX.Y.Z origin/main && git push origin vX.Y.Z
```

`.github/workflows/release.yml` refuses a tag that differs from the Cargo version or is not on main, runs all of
CI, then creates a GitHub Release with `den-core-X.Y.Z-native.zip`, `-web.zip` and `-web-tizen3.zip` (each
package exactly as `scripts/vendor.mjs` lays it out, with its `SOURCE.json`, which also records the `release` tag,
and `THIRD-PARTY-LICENSES.md`), the XCFramework alone as `-DenCoreFFI.xcframework.zip`, and `SHA256SUMS`. The release
notes carry a SwiftPM `binaryTarget(url:checksum:)` snippet for that XCFramework.

CI checks out [den-spec](https://github.com/oxyc/den-spec) at a commit pinned in `.github/workflows/ci.yml`; bump it
there when den-spec changes a vector.

## Verification

The wire fixtures come from den-spec. `tests/fixtures/policy-v1.json` is the same hand-authored contract
run through Rust, the real native library in DenKit tests, and real browser WASM in web tests.
DenKit also exercises current-state supersession, outage replay, receipt persistence, and conservative
sub-millisecond remote ordering. Web tests exercise offline encrypted journal recovery. Run the browser
CSP/offline smoke with `node test/sync-policy-browser.mjs` from den-edge/web after installing Playwright.

No stored history is migrated, cleared, or compacted by this extraction. Wire-v2 rows and tracker event-v1
IDs/timestamps remain unchanged. Signed historical timestamps are supported. Policy errors pause affected
work; the journal remains the recovery source. No sync worker is implemented or deployed.
