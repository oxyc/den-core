# Contributing to den-core

den-core holds the rules Den's clients share, in Rust: library merges, clock stamps, tracker events, job and source
projections, the recovery code and assistant crypto. The Apple apps call it through a UniFFI binding, Den Web
through WASM, and both through the same versioned JSON API (`evaluate`). A rule fixed here is fixed for every
client at once. The [README](README.md) covers the crates, packages and pinned tool versions.

## Build and test

CI (`.github/workflows/ci.yml`) uses Rust 1.95.0 and needs [den-spec](https://github.com/oxyc/den-spec) checked out,
because the store and library tests read its vectors and fail without them:

```sh
git clone https://github.com/oxyc/den-spec ../den-spec
DEN_SPEC_DIR=../den-spec bash scripts/build-bindings.sh --only checks    # rustfmt, then cargo test --locked --workspace
cargo clippy --workspace --all-targets --locked -- -D warnings
```

The WASM packages (Node 24, `wasm-bindgen-cli` 0.2.130 and Binaryen `version_133`'s `wasm-opt` and `wasm2js` in
`.tools/bin`, as the README describes):

```sh
npm ci --ignore-scripts
bash scripts/build-bindings.sh --only wasm
node scripts/test-wasm.mjs
node scripts/test-wasm-lifecycle.mjs
```

The native packages (macOS with Xcode, and the Apple targets the README lists):

```sh
bash scripts/build-bindings.sh --only native
swift build --package-path Swift
```

CI then combines both outputs and checks the packages clients receive with `node scripts/test-vendor.mjs`.

CI pins den-spec to a commit (`ref` on its checkout in `ci.yml`). When a den-spec change should reach this repo,
bump that SHA in a pull request; use the same den-spec commit in your local checkout. See the README's
[Releases](README.md#releases) for how a version is cut.

## Adding or changing an operation

1. Add a `Request` variant (serde `tag = "op"`, snake_case) in `crates/den-sync/src/lib.rs`, the function behind
   it, and its re-export.
2. Add a case to `crates/den-sync/tests/fixtures/policy-v1.json`. `shared_binding_contract` runs every case through
   `evaluate`, and the same file runs through the native library and the browser WASM in the clients' tests, so it
   is the contract every binding is held to.
3. Keep it pure: no clocks, storage, network, credentials or async runtime. Time and provider facts arrive as
   inputs (`now` is an argument).

Invalid input is an error, never an empty state or an acknowledgement.

## Conventions

- **Formats come from den-spec.** A change to a wire format starts there, as a new version file, never an edit to
  a released one; den-core's vectors follow it.
- **Generated code is regenerated, not edited.** Bindings, vendored packages and `THIRD-PARTY-LICENSES.md`
  (`node scripts/third-party-licenses.mjs`) come from the scripts; regenerate both packages together.
- **rustfmt's defaults (width 100).** The gate is `cargo fmt --all -- --check` in `scripts/build-bindings.sh`; run
  `cargo fmt --all` rather than wrapping by hand.
- **Mind the WASM cost.** Den Web calls these operations on its hot paths. A change that makes a frequent operation
  slower or the module larger needs a measurement (`node bench/season-projection.mjs` is one).

## Pull requests

- One change per pull request, with a policy fixture case or test that fails without it.
- For anything large (a new operation family, a new crate), open an issue first.
- Comments say what the code does and why, not the history of the change.
- Security problems go through [SECURITY.md](SECURITY.md), not an issue.
