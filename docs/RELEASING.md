# Releasing

> For: maintainers who publish a release. Contains: how a release is made and how updates reach users.

A release is made by pushing a version tag. Building and publishing happen in
`.github/workflows/release.yml`; the update flow is described in
[ARCHITECTURE.md](ARCHITECTURE.md#updates).

## Before the first release

- `REPOSITORY_URL` in `crates/mygearpanel-app/src/updates.rs` must name the
  GitHub repository (it does: `infy1995/mygearpanel`). If the repository is
  ever moved or renamed, change it; the release workflow fails while it
  points elsewhere.
- The Velopack package id is `MyGearPanel` (`PACK_ID` in the workflow). It can
  never change afterwards: it names the folder MyGearPanel is installed in,
  and the updater does not compare it, so nothing would stop a wrong one.
- On GitHub, once the repository is pushed (repository settings, no files):
  - **Branch protection** for `main`: changes only through pull requests,
    and the CI jobs must pass before merging.
  - **CodeQL**: Settings → Code security → CodeQL analysis → "Default
    setup". It detects Rust and GitHub Actions by itself. Free for public
    repositories; private ones need GitHub Code Security.
  - **Immutable releases**: a published release keeps its files and its tag
    for good.
  - **Tag rules** (the ruleset "Release tags"): a pushed `v*` tag cannot be
    moved or deleted.

## Changelog and release notes

[CHANGELOG.md](../CHANGELOG.md) is generated from the commit messages with
[git-cliff](https://git-cliff.org) (configuration: [cliff.toml](../cliff.toml))
and then edited by hand. Only `feat`, `fix` and `perf` commits and breaking
changes (`!`) appear; everything else is internal. That is why their
descriptions are written for users (CONTRIBUTING.md, "Commits").

The reviewed section of a version is used twice by the release workflow:
as the text of the GitHub Release and as the release notes inside the
Velopack package (the app does not show them yet). The workflow
stops when CHANGELOG.md has no section for the tagged version, or an empty
one.

The workflow puts links to the downloads above that section, also for a test
release. Below it, the text of a normal GitHub Release has "New contributors"
(everyone whose first pull request was merged since the last normal release,
except the owner of the repository and bots; left out when nobody is new), all
merged pull requests, folded up under "What's Changed", and a link to all
commits. The workflow gets them from GitHub with `scripts/release-changes.ps1`;
they are not in CHANGELOG.md. When GitHub does not answer, the release goes out
without them. A preview, which changes nothing:

```powershell
.\scripts\release-changes.ps1 v0.2.0 infy1995/mygearpanel
```

Install git-cliff once (it is a Rust program, like MyGearPanel):

```powershell
cargo install --locked git-cliff
```

Do not edit the top of CHANGELOG.md (everything up to `## [Unreleased]`):
git-cliff finds it by its exact text in `cliff.toml` and inserts every new
release right below it.

## Steps

`main` takes changes only through pull requests, so the release commit goes
through one too. The tag comes after the merge.

1. On a new branch, bump `version` in the root `Cargo.toml`
   (`[workspace.package]`), following [Semantic Versioning](https://semver.org/).
2. Update the crate versions in `Cargo.lock` (CI builds with `--locked`):
   `cargo update --workspace`, in the repository. The git hooks run the
   checks.
   Do checks 4 to 7 of [Checks by hand](#checks-by-hand) with a release build.
   Checks 1 to 3 need an installed one: do them with a test release (below), or
   right after publishing.
3. Generate the changelog section from the commits since the last normal
   release:

   ```powershell
   .\scripts\changelog.ps1 0.2.0
   ```

   This runs `git cliff --unreleased --tag v0.2.0 --prepend CHANGELOG.md`.
   (`git cliff --unreleased` alone only prints a preview.)
4. Read the new `## [0.2.0]` section and edit it for users: start with one
   short paragraph that sums up the release, reword entries a user would
   not understand, merge duplicates and drop entries that do not matter to
   them. Breaking changes say what the user has to do.
   The people who read it decide whether to install or update, so:
   - Say what they can do now, not what was changed in the code. Start an entry
     with the feature or the device in bold.
   - Use the words people search for: "key remapping", not "other work for keys".
   - Put the most important entry first. Join small ones; about ten entries are
     enough, because the full list is below the text.
   - List only bugs that users of the last release could meet.
   - Limits and steps that users must know go last, under `### Good to know`.
   - Do not write how to download or who contributed: the workflow and GitHub add
     that.
   - Write each paragraph and each list entry on one line: a GitHub Release shows
     every line break.
5. Commit everything together: `chore: release 0.2.0`. Open a pull request
   and merge it when CI passes.
6. Tag the release commit on `main`, not the one on the branch: the merge
   gives it a new hash. Check that the newest commit is the release commit,
   then push the tag. This publishes the release, and nothing about it can be
   changed afterwards except its text:

   ```powershell
   git switch main
   git pull --ff-only
   git log --oneline -1
   git tag v0.2.0
   git push origin v0.2.0
   ```

7. The workflow checks that the tag equals the version (`v` + version) and
   that CHANGELOG.md has a section for it, tests, builds, packs with
   Velopack (with that section as release notes) and signs an attestation for
   the files. It uploads them to a draft, renames the installer from
   `MyGearPanel-win-Setup.exe`, the name Velopack gives it, to
   `MyGearPanel-Setup.exe`, sets the notes (links to the downloads, the changelog
   section, the lists from GitHub) and, with its last request, publishes the
   release.

## Checks by hand

Run these on Windows 11 with a device that has a battery connected. The list is
only for what neither a test nor `scripts/ui-check.ps1` can check and a release
could break for many users. How a new feature or device was tried goes in its
pull request, not here.

1. **Install an update.** Install a version older than the newest release and
   change a device setting and a preference. In Settings click "Check for
   updates", then "Update and restart". MyGearPanel starts again on the Settings
   page with "MyGearPanel was updated to ..."; the setting and the preference
   are kept.
2. **Failed download.** As in check 1, but disconnect the network before you
   click "Update and restart". The page says "Could not update: ..." with a
   "Try again" button. Connect the network and click it: the update is installed.
3. **Start with Windows.** With an installed build, sign out and in. No window
   opens, the widgets (or the tray icon) appear and the device has its saved
   settings. Turn off "Start with Windows" in Settings: the entry in Task
   Manager, Startup apps, disappears.
4. **Lock, sleep and sign-out.** Lock the computer, then let it sleep and wake
   it: the devices connect again, and the lights and the display of a keyboard
   that MyGearPanel controls are back. Change a setting and sign out at once:
   after the sign-in it is as you left it.
5. **Scaling.** With the display scaling at 100 % and 150 %, and with two
   monitors at different scaling, the widgets and the tray icon are sharp and
   have the right size.
6. **Taskbar.** With "Automatically hide the taskbar" on, the widgets slide
   together with the taskbar. With a video in full screen, no widget is on top
   of it.
7. **Screen reader.** Turn on Narrator (Win + Ctrl + Enter) and go through a page of a
   device with Tab and the arrow keys: each control is read with its name, its state and its
   value. Turn a switch, move a slider, choose another tab and type in a field: each does
   the same as without Narrator. On a keyboard walk over the keys with the arrow keys:
   each is read with its name and what the tab shows of it, and Space picks it.

## When the release workflow fails

Nothing is public until the last request of the workflow, so a failed run
leaves at most a draft that only maintainers see.

- **The cause is outside the repository** (GitHub or a download did not
  answer): run the failed job again. It deletes the draft and starts over.
- **The cause is in the repository**: the tag names the wrong commit. Delete
  the draft on the release page, switch the ruleset "Release tags" off,
  delete the tag (`git push origin --delete v0.2.0`, `git tag -d v0.2.0`),
  switch the ruleset on again, merge the fix and tag the new commit.
- **The release is already published**: it cannot be replaced. Fix the
  problem in the next version.

## Checking a file

Everyone can check that a downloaded file was built by the release workflow
of this repository, with the [GitHub CLI](https://cli.github.com):

```powershell
gh attestation verify MyGearPanel-Setup.exe --repo infy1995/mygearpanel
```

This is not a code signature: Windows SmartScreen does not know about it.

## Test releases

A test release lets a few people try installing and updating before the real
release. It follows the steps above, with these differences:

- The version is `X.Y.Z-rc.N`, for example `0.2.0-rc.1`, then `0.2.0-rc.2`.
  The hyphen alone makes it a test release: the workflow publishes it as a
  GitHub pre-release, with nothing to set by hand.
- Only an installed test version is offered newer test versions, and then the
  final one. A normal version never sees them. To try the first one, download
  its `MyGearPanel-Setup.exe` from GitHub Releases.
- Its changelog section is short and written by hand: two or three sentences
  on what to try. `changelog.ps1` writes the heading with all changes since
  the last normal release; replace the list with your text, or write the whole
  section yourself.
- The section of the final version covers everything since the last normal
  release, also what the test releases already had: `cliff.toml` does not
  count their tags. The sections of the test releases stay below it.

## License texts

The installer, the updates and the portable zip carry the license of MyGearPanel
and the notices of everything built into it. `scripts/licenses.ps1` collects
them from the crates themselves, so there is no list to maintain. It fails
when a crate ships no license file: then add its text from its repository as
`assets/licenses/<crate>.txt`.

The installer and the updater come ready-made with Velopack and contain more
libraries. Their notices are in `assets/licenses/velopack-programs.txt`, which
`scripts/velopack-licenses.ps1` writes from the source of Velopack.

## Updating Velopack

The `velopack` crate in `Cargo.toml` and `VPK_VERSION` in the release
workflow must always have the same version. When
Dependabot updates the crate, its pull request fails until these follow in it:

1. Set `VPK_VERSION` to the new version.
2. Run `.\scripts\velopack-licenses.ps1`. It stops when a new library ships no
   license file: add its text like above.
3. Compare `assets/licenses/velopack.txt` with the `LICENSE` of the new version.
