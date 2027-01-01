# Windows CI and tag releases

A push to main starts two parallel jobs for the locked Stash release binary and its session test harness. Each compiles only when no trusted match exists. Every run executes the session tests. As soon as the production binary is ready, three native Windows x64 jobs run in parallel for lint, workspace tests, and the optimized build with UI smoke checks. Local Cargo builds still compile the separate locked Stash workspace.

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
