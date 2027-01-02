# Windows CI and tag releases

Four jobs run in parallel on native Windows x64. The release build links `smooth-vault` directly into `smooth.exe`. No external vault executable is extracted or downloaded. Lint and tests use the same locked workspace graph. CI omits debug symbols from the test profile and retains assertions. The timings-check and timings-release artifacts contain Cargo reports.

The sessions job builds a separate test harness for the vendored code. It checks sessions, placement, Google request formatting, WinUtil navigation and two-way merging of synthetic passwords and 2FA records. The merge test uses encrypted snapshots without contacting Google. Only the test harness can be reused across source revisions with identical inputs. The downloader validates the workflow, origin, successful main push, archive hash and exact file names. Pull requests compile it from source. Never upload real vaults, OAuth files or tokens.

## Releasing and measuring

Push the release commit to main, then push the matching numeric version tag. The tag workflow can wait for main CI. It accepts a tested Smooth executable only for the exact commit, then checks the digest, version, runtime dependencies and checksums. When no eligible run exists the release calls the complete CI workflow. Only the tag publish job can attest and publish.

Run **ci** manually on main to measure a warm build after a successful push. Choose **cold** to recompile the test harness. The download cache for crate archives can still be warm. In **release**, a manual run performs a packaging rehearsal without publishing. Choose **rebuild** to exercise the full fallback. Compare job timestamps for the x64 upload, completion of all checks and packaging separately. A rehearsal excludes attestation and publication.

Run `python -B .github/test_artifacts.py` for offline selection and integrity checks.


## Local builds

On Windows run `cargo build --release --locked --timings -p smooth-shell`. The library manifest in `winutil/vault` shares sources with the vendored test target. Keep the manifests in sync when changing dependencies. Inspect `target/cargo-timings` to compare clean builds with the same toolchain.
