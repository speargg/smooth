# Smooth fork releases

- Work on `main` in `speargg/smooth`. To incorporate upstream changes, merge `fursonek/smooth:main` into the fork and resolve conflicts before cutting a release. Keep `REPO` in `crates/core/src/release.rs` pointed at `speargg/smooth`.
- When asked to prepare a release, choose a stable numeric version `X.Y.Z` greater than the latest published fork version. Set `[workspace.package].version` in `Cargo.toml`, refresh the workspace package entries in `Cargo.lock` with `cargo update --workspace`, and add or complete the `## X.Y.Z` section in `CHANGELOG.md`. Write the notes for users because the app displays them. Remove any unreleased placeholder from the section being published.
- Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked --keep-going`, `cargo test --workspace --locked`, and `cargo build --release --locked -p smooth-shell` on Windows or verify the corresponding jobs in [GitHub Actions](https://github.com/speargg/smooth/actions).
- Keep the upstream release build conventions for Windows x64. Use the native x64 runner, preserve the startup and version checks, and publish `smooth.exe` with `SHA256SUMS.txt`. This fork builds only x64 in CI and for releases. Preserve that scope when merging upstream workflow changes.
- Verify that the tag matches `smooth.exe --version` and that the [latest release](https://github.com/speargg/smooth/releases/latest) contains `smooth.exe` and `SHA256SUMS.txt`. The updater requires a stable release with a matching architecture asset and a SHA-256 digest in the GitHub release API. Install a build from this fork once to switch an existing installation over to the fork's update channel.

## Publishing a requested release

1. Push the complete release commit to `origin/main` and record its SHA. For the fastest release, wait for the **ci** push run on that SHA to succeed. Check all five jobs (`stash`, `sessions`, `lint`, `check`, `release`). The CI job named `release` uploads `smooth-x64` and runs smoke checks. It does not publish a GitHub Release.
2. Tag that exact SHA with `git tag vX.Y.Z <release-sha>` and push only that tag with `git push origin refs/tags/vX.Y.Z`. If the release needs another change, repeat step 1 with the updated commit before tagging.
3. Monitor `.github/workflows/release.yml` through `publish` and verify the published assets as described above. The tag workflow can wait for an in-progress main run. It verifies and reuses `smooth-x64` from a successful push to main for the exact tagged SHA. A skipped `rebuild` is expected on reuse. A missing or expired artifact triggers full CI. Investigate any integrity failure before retrying.

Manual runs of **release** rehearse packaging only. Manual CI runs cannot supply the release executable. See [Windows CI and tag releases](docs/BUILD-CI.md) for reuse rules, test coverage and timing reports.
