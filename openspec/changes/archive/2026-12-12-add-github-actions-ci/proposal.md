# Proposal

## Why

Nothing runs on GitHub: there is no workflow under `.github/`, so no CI job executes the workspace gates on native Windows and no required check protects `main`. `openspec/specs/test-verification/spec.md` requires a protected merge gate with native Windows workspace verification and actual service-side protection; the archived `require-native-windows-test-gate` change left wiring the provider job as an unchecked external task because the provider was unidentified at the time. The remote is GitHub (`no1wudi/hand`, default branch `main`), so the provider is identified and the job can be defined.

## What Changes

- Add `.github/workflows/ci.yml`, run on pull requests targeting `main` and on pushes to `main`, with two jobs:
  - `host` on native Linux and native Windows: the four workspace gates through Cargo directly — `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` (every unit and integration suite in the workspace), `cargo doc --workspace --no-deps --document-private-items --locked` — with `TMPDIR=/tmp` on Linux.
  - `firmware` on Linux: a clean-checkout compile of the board firmware with the pinned submodules and the ARM toolchain (`-DPICO_NO_PICOTOOL=1`), with no UF2 publication.
- Correct the CI sentence in `AGENTS.md` ("CI builds the firmware and runs nothing else").
- **Not BREAKING**: no product code, wire format, fixture or specification requirement changes.

Recorded assumptions, to be corrected if wrong:

- No macOS runner is added. Native macOS verification therefore stays outside CI and remains not verified there; this is not a deferral of any required native-host check, which the specification still requires to be executed by a human on a Mac.
- No lint job (`openspec validate`, `clang-format`, `ruff`) is added; those stay in `.githooks/pre-commit`.
- The Rust toolchain is pinned to 1.100.0.

## Capabilities

### New Capabilities

None. CI configuration is tooling: the workflow realizes the existing `test-verification` requirements instead of changing any requirement text.

### Modified Capabilities

None. No `openspec/specs/*` requirement or scenario changes, so this change declares `skip_specs: true`.

## Impact

- New `.github/workflows/ci.yml`; a one-sentence edit to `AGENTS.md`. No Rust, C, fixture or specification file is touched.
- GitHub Actions usage: two host jobs and one firmware job per pull request and per push to `main`. The workflow uses only `actions/checkout`, referenced by its semantic version tag, the runner's preinstalled `rustup` and `apt` for the ARM toolchain; it adds no product dependency.
- Branch protection on `main` (requiring the checks `CI / host (ubuntu-24.04)`, `CI / host (windows-latest)` and `CI / firmware`) lives in GitHub repository settings, not in this repository. Until it is configured and confirmed, and until the first real run passes, the protected-gate requirement remains not verified.
- The first native Windows run is new evidence: the Windows suites have never executed on a CI runner, so its outcome is unknown until the workflow runs.
