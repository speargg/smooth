# Windows CI and tag releases

Five native Windows x64 jobs start together. Stash and its session test harness compile only on a trusted miss. Session tests always run. The lint, workspace test and release jobs first build everything except smooth-shell. Only the shell embeds Stash. Each consumer waits for the production artifact in this workflow run, verifies the archive digest and file list, and passes the executable's SHA-256 to the shell build script. The polling timeout is 20 minutes. Local Cargo builds still compile the separate locked Stash workspace.

The test job covers the workspace in two disjoint commands, `cargo test --workspace --exclude smooth-shell --locked` and `cargo test -p smooth-shell --locked`. CI omits test debug symbols while retaining debug assertions. Lint still finishes with a full workspace pass. The final release command still targets smooth-shell. For per-crate MSVC timing reports, download the timings-check, timings-release and (on a miss) timings-stash artifacts.

## Reuse rules

- Only a successful push to main in this repository from `.github/workflows/ci.yml` can supply a prior executable. Pull requests build Stash from source. Manual runs cannot seed later releases.
- The Stash key covers its entire tracked subtree, the Cargo configuration, the CI workflow, the artifact and build scripts, toolchain versions, Rust flags, architecture and Windows runner image. Changes to the Smooth version alone leave this key intact. The binary and test harness use separate names with the same input fingerprint.
- GitHub Actions cache holds downloaded crate archives. Each job builds in a fresh target directory. Cross-run executable reuse goes through the Actions artifact API. The downloader validates the run, archive digest and exact filenames before writing files. Smooth's build script checks the expected SHA-256 of the transferred Stash executable.
- A missing or expired artifact causes a build. A digest or content mismatch stops the workflow. Never override this failure by feeding a downloaded binary directly to Cargo.
- Tests use synthetic data. Never upload user vaults, Google configuration or tokens as artifacts or cache entries.

## Releasing and measuring

Push the release commit to main, then push the matching numeric version tag. The tag workflow can wait for main CI. It accepts a tested Smooth executable only for the exact commit, then checks the digest, version, runtime dependencies and checksums. When no eligible run exists the release calls the complete CI workflow. Only the tag publish job can attest and publish.

Run **ci** manually on main to measure a warm build after a successful push. Choose **cold** to ignore previous Stash executables. The download cache for crate archives can still be warm. In **release**, a manual run performs a packaging rehearsal without publishing. Choose **rebuild** to exercise the full fallback. Compare job timestamps for the x64 upload, completion of all checks and packaging separately. A rehearsal excludes attestation and publication.

Run `python -B .github/test_artifacts.py` for offline selection and integrity checks.


## Local rebuilds

The shell watches Stash manifests, lockfile, build script, assets and Rust sources including renew. Extend this list when adding build inputs outside these paths. Android files, documentation and nested target directories no longer invalidate the local shell build.

To measure each release profile, use a separate empty target directory per trial. Run the following in PowerShell from the repository root:

```powershell
cargo build --release --locked --timings --manifest-path winutil/third_party/stash/Cargo.toml --target-dir target/stash-build --bin stash
cargo build --release --locked --timings -p smooth-shell --target-dir target/shell-trial
```

The second command reuses the local Stash build. Compare the cargo-timings reports and executable sizes on the same toolchain with the same flags.
