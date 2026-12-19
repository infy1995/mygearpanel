# Releasing

> For: maintainers who publish a release. Contains: how a release is made and how updates reach users.

A release is made by pushing a version tag. Everything else happens in
`.github/workflows/release.yml`; the update flow is described in
[ARCHITECTURE.md](ARCHITECTURE.md#updates).

## Before the first release

- `REPOSITORY_URL` in `crates/omnigear-app/src/updates.rs` must name the
  GitHub repository (it does: `infy1995/omnigear`). If the repository is
  ever moved or renamed, change it; the release workflow fails while it
  points elsewhere.
- The Velopack package id is `OmniGear` (`PACK_ID` in the workflow). It can
  never change afterwards: installed copies only accept updates with the
  same id.
- On GitHub, once the repository is pushed (repository settings, no files):
  - **Branch protection** for `main`: changes only through pull requests,
    and the CI jobs must pass before merging.
  - **CodeQL**: Settings → Code security → CodeQL analysis → "Default
    setup". It detects Rust and GitHub Actions by itself. Free for public
    repositories; private ones need GitHub Code Security.

## Changelog and release notes

[CHANGELOG.md](../CHANGELOG.md) is generated from the commit messages with
[git-cliff](https://git-cliff.org) (configuration: [cliff.toml](../cliff.toml))
and then edited by hand. Only `feat`, `fix` and `perf` commits and breaking
changes (`!`) appear; everything else is internal. That is why their
descriptions are written for users (CONTRIBUTING.md, "Commits").

The reviewed section of a version is used twice by the release workflow:
as the text of the GitHub Release and as the release notes inside the
Velopack package, which the app can show as "What's new". The workflow
stops when CHANGELOG.md has no section for the tagged version, or an empty
one.

Install git-cliff once (it is a Rust program, like OmniGear):

```powershell
cargo install --locked git-cliff
```

Do not edit the top of CHANGELOG.md (everything up to `## [Unreleased]`):
git-cliff finds it by its exact text in `cliff.toml` and inserts every new
release right below it.

## Steps

1. Bump `version` in the root `Cargo.toml` (`[workspace.package]`), following
   [Semantic Versioning](https://semver.org/).
2. Update the crate versions in `Cargo.lock` (CI builds with `--locked`):
   `cargo update --workspace`, in the repository. Then run
   `scripts/check.ps1`.
3. Generate the changelog section from the commits since the last tag:

   ```powershell
   .\scripts\changelog.ps1 0.2.0
   ```

   This runs `git cliff --unreleased --tag v0.2.0 --prepend CHANGELOG.md`.
   (`git cliff --unreleased` alone only prints a preview.)
4. Read the new `## [0.2.0]` section and edit it for users: start with one
   short paragraph that sums up the release, reword entries a user would
   not understand, merge duplicates and drop entries that do not matter to
   them. Breaking changes say what the user has to do.
5. Commit everything together: `chore: release 0.2.0`.
6. Tag that commit and push both:

   ```powershell
   git tag v0.2.0
   git push origin main v0.2.0
   ```

7. The workflow checks that the tag equals the version (`v` + version) and
   that CHANGELOG.md has a section for it, tests, builds, packs with
   Velopack (with that section as release notes) and publishes the GitHub
   Release with `Setup.exe`, the update packages and the same notes.

## Updating Velopack

The `velopack` crate in `Cargo.toml` and `VPK_VERSION` in the release
workflow must always have the same version. Change both in one commit.
