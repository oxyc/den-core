# Contributing to den-core

den-core holds the shared, pure Rust policy crates used by Den's clients (Apple TV, iPhone, iPad, Den Web and
smart TVs). `README.md` documents the crates, toolchain versions, bindings and release flow; read it before
changing behavior.

## Build and test

CI (`.github/workflows/ci.yml`) runs checks, WASM, native Apple and vendor verification. Run these locally
before opening a pull request:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --locked --workspace
```

- `crates/den-store` contract tests read binary vectors from [den-spec](https://github.com/oxyc/den-spec)
  (as a sibling `../den-spec` checkout or via `DEN_SPEC_DIR`). CI pins `den-spec` to a specific commit in
  `.github/workflows/ci.yml`; bump that SHA intentionally when taking up new vectors. Set
  `DEN_SPEC_OPTIONAL=1` only when running without a spec checkout.
- When changing anything that reaches `bindings/native` or `bindings/web`, rebuild and verify the bindings
  with `bash scripts/build-bindings.sh` (and `node scripts/test-wasm.mjs`, `node scripts/test-wasm-lifecycle.mjs`,
  `node scripts/test-vendor.mjs`). Do not hand-edit generated bindings.
- After a dependency change, refresh `THIRD-PARTY-LICENSES.md` with `node scripts/third-party-licenses.mjs`.

## Conventions

- **Pure by contract.** `den-sync` has no clocks, storage, network, credentials or async runtime; every time
  and external fact arrives as input.
- **No provider logic in client bindings.** `crates/den-sync` and the native/WASM bindings carry only
  provider-neutral rules and playback facts. Provider-specific queue policy lives in
  `crates/den-provider-policy` and must never become a dependency of `bindings/native` or `bindings/web`.
- **Add new ops to the contract fixture.** Every `den-sync` request variant gets a case in
  `crates/den-sync/tests/fixtures/policy-v1.json`, which `shared_binding_contract` exercises across Rust,
  Swift and WASM.
- **Keep `SOURCE.json` truthful.** Rebuilding packages via `scripts/vendor.mjs` records tool versions,
  artifact hashes and `cargoFeatures` so consumers can verify what went into each build.

## Pull requests

- Keep changes focused — one fix or rule change per PR, with tests that prove the behavior.
- Comments explain what the code does and why, never review history or private issue trackers.
- Do not commit secrets, credentials or real release/user data in fixtures.
