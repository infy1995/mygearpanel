# Notes for AI coding sessions

- The map of all docs ("I want to ... read ..."): [docs/README.md](docs/README.md).
- Follow [CONTRIBUTING.md](CONTRIBUTING.md) (the coding standard, including
  "Code style (one voice)"; imitate `crates/omnigear-core/src/setting.rs`)
  and, for new devices, [docs/ADDING_A_DEVICE.md](docs/ADDING_A_DEVICE.md).
  Architecture: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
  Releases and updates (Velopack): [docs/RELEASING.md](docs/RELEASING.md).
- After every change run `scripts/check.ps1` from PowerShell (fmt, clippy,
  test, doc, natively on Windows). Formatting fixes: `scripts/check.ps1 --fix`.
- Git hooks (`.githooks/`: commit-msg, pre-commit) are installed; never
  bypass them (`--no-verify` is forbidden). Guardrails: CONTRIBUTING.md.
- This project is built, tested and run on Windows (MSVC toolchain), not in
  WSL. This is an exception for OmniGear only; it overrides the global
  "test in WSL, nothing on Windows" rule just here. Linux is covered by CI
  (`scripts/check.sh` has the same steps for Linux machines).
- Never copy code from other projects (HeadsetControl, Solaar, OpenRGB, ...):
  read them to understand, then write our own. Plain facts (VID/PID, command
  numbers) may be used; they go in `docs/protocols/<vendor>.md` with sources.
- Before using an external crate's API, check its current docs (Context7)
  for the version in `Cargo.toml`; do not rely on memory.
- Never write firmware-related code.
- No AI attribution anywhere: no `Co-Authored-By`, no "Generated with ..." in
  commits, PRs, code or docs. The one exception, chosen by the owner, is the
  sentence "OmniGear is built with the help of Claude AI." in README.md.
  Commits use Conventional Commits.
