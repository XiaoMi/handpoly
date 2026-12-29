# Tasks

## 1. Workspace version inheritance

- [x] 1.1 Add `version.workspace = true` to `crates/hand/Cargo.toml`, `crates/contracts/Cargo.toml`, `crates/control-link/Cargo.toml` and `crates/daemon/Cargo.toml`, placed after `name` as `crates/test-support/Cargo.toml` does, and verify `cargo metadata --format-version 1 --no-deps` reports `0.1.0` for all five workspace packages
- [x] 1.2 Regenerate `Cargo.lock` with `cargo build -p hand` and verify the four `hand*` entries under the workspace read `version = "0.1.0"` and `cargo build -p hand --release --locked` succeeds

## 2. Build script

- [x] 2.1 Create `crates/hand/build.rs` that runs `git rev-parse --short HEAD` from `CARGO_MANIFEST_DIR`, prints `cargo:rustc-env=HAND_COMMIT=<short>` on a non-empty answer, and on a failed or empty answer prints one `cargo:warning` and emits no variable; declare it with `build = "build.rs"` in `crates/hand/Cargo.toml` and verify `cargo build -p hand` prints the warning and still succeeds when run from a copy of the tree with `.git` removed
- [x] 2.2 In `build.rs`, walk up from `CARGO_MANIFEST_DIR` to the first `.git/HEAD`, emit it as `cargo:rerun-if-changed` together with the ref it names (`refs/heads/<branch>`), which is the file a new commit actually rewrites, print a `cargo:warning` when no `.git/HEAD` is found, and verify in a plain clone that an ordinary rebuild does not re-run the script while a new commit does and changes the emitted hash

## 3. Version line

- [x] 3.1 Replace `version` in the `#[command(...)]` attribute in `crates/hand/src/cli.rs` with `version = version_line()`, where `version_line()` renders `"<version> (<commit>)"` from `option_env!("HAND_COMMIT")` and `env!("CARGO_PKG_VERSION")`, and the bare version when the variable is absent; verify `cargo run -q -p hand -- --version` prints `hand 0.1.0 (<short>)` with the same `<short>` as `git rev-parse --short HEAD`, and `hand --help` shows the same string
- [x] 3.2 Add a unit test beside `version_line()` that feeds `Some("caf30a5")` and `None` through the formatting helper and asserts `"0.1.0 (caf30a5)"` and `"0.1.0"`, and verify `cargo test -p hand --lib` passes

## 4. Integration test

- [x] 4.1 Tighten `version_is_reported` in `crates/hand/tests/cli_shape.rs` to assert stdout equals `format!("hand {} ({short})\n", env!("CARGO_PKG_VERSION"))` where `short` is the test's own `git rev-parse --short HEAD`, and verify `cargo test -p hand --test cli_shape version_is_reported` passes

## 5. Verification

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p hand --test cli_shape` and `cargo test -p hand --lib` natively on Windows; workspace-wide `cargo test --workspace` on Windows and Linux, and `cargo doc`, are covered by the CI required checks
