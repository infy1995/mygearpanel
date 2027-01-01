# Notes for AI coding agents

For: AI coding agents of any tool (Claude Code reads this file through
`CLAUDE.md`). Contains: the rules every agent session in this repository
follows, and where to find the rest.

- The map of all docs ("I want to ... read ..."): [docs/README.md](docs/README.md).
- Follow [CONTRIBUTING.md](CONTRIBUTING.md) (the coding standard, including
  "Code style (one voice)"; imitate `crates/mygearpanel-core/src/setting.rs`)
  and, for new devices, [docs/ADDING_A_DEVICE.md](docs/ADDING_A_DEVICE.md).
  Architecture: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
  Releases and updates (Velopack): [docs/RELEASING.md](docs/RELEASING.md).
- Reviewing a pull request or your own branch: follow
  [docs/REVIEWING.md](docs/REVIEWING.md). The skill `mygearpanel-review` starts
  it.
- Adding a device or extending a driver: the skill `mygearpanel-add-device`
  starts it.
- Skills lie in `.agents/skills/` and `.claude/skills/` (Claude Code); both
  copies of a skill must stay the same.
- Every commit must pass fmt and clippy: the pre-commit hook runs
  `scripts/check.ps1 --quick`. Every push must pass `scripts/check.ps1` (fmt,
  clippy, test, doc, natively on Windows): the pre-push hook runs it. Do not
  run either by hand before a commit or a push, the hooks do. Before you
  commit or hand over, run the tests of the crates you changed
  (`cargo test -q -p <crate>`). Formatting fixes: `scripts/check.ps1 --fix`.
- Git hooks (`.githooks/`: commit-msg, pre-commit, pre-push) are installed; never
  bypass them (`--no-verify` is forbidden). Guardrails: CONTRIBUTING.md.
- This project is built, tested and run on Windows (MSVC toolchain), not in
  WSL. This is an exception for MyGearPanel only; it overrides the global
  "test in WSL, nothing on Windows" rule just here. Linux is covered by CI
  (`scripts/check.sh` has the same steps for Linux machines, but for the check of
  the CI summaries, which needs PowerShell).
- Never copy code from other projects (HeadsetControl, Solaar, OpenRGB, ...):
  read them to understand, then write our own. Plain facts (VID/PID, command
  numbers) may be used; they go in `docs/protocols/<vendor>.md` with sources.
- Before using an external crate's API, check its current docs for the
  version in `Cargo.toml`; do not rely on memory.
- MyGearPanel stays light. Before changing work in the background or adding a
  dependency, read CONTRIBUTING.md "Stay light": no polling, and measure.
- Before a change of the UI read
  [docs/BUILDING_A_PAGE.md](docs/BUILDING_A_PAGE.md) and
  [docs/DESIGN.md](docs/DESIGN.md).
- When you build or change a page or a widget, make it look finished, not
  only correct: one main visual, icons where a common sign exists, a live
  preview instead of words, and only the options that apply. Stay within
  [docs/DESIGN.md](docs/DESIGN.md), and look at a screenshot critically
  before you call it done.
- Pages of all devices (keyboards, headsets, mice) are built from the same
  shared elements. Add a new element only for something a device has extra
  and no existing element fits, and make it a reusable widget too
  (CONTRIBUTING.md, "UI: reuse elements"; the list of what exists:
  docs/BUILDING_A_PAGE.md, "Elements").
- Never write firmware-related code.
- Everything on GitHub and in the repository is in English, also when you
  talk to the owner in another language (CONTRIBUTING.md, "Language").
- Do not add AI attribution on your own: no `Co-Authored-By`, no "Generated
  with ..." in commits, PRs, code or docs. Contributors may choose to have it
  in their own commits and pull requests: add it there only when the person
  you work for asks for it. Code and docs stay without it, except for the
  sentence "MyGearPanel is built with the help of Claude AI." in README.md.
- Commits use Conventional Commits. Before writing a commit message (also
  in a plan you hand to other agents), read CONTRIBUTING.md "Commits":
  `feat`, `fix` and `perf` are for users and end up in the changelog;
  everything internal is `refactor`, `test`, `docs` or `chore`.
- Fixes to commits of a branch that is not merged yet are
  `git commit --fixup <sha>`, squashed with `git rebase --autosquash main`
  before the merge; never a separate `fix(...)` commit (CONTRIBUTING.md,
  "Commits").
- Every piece of work is a GitHub issue, grouped in a milestone when it
  belongs to a planned release. Small changes found while working need
  no issue: a docs or agent-rules fix, a typo, a comment, a small refactor
  that changes no behaviour. They go into the current pull request as
  their own `docs:`/`chore:`/`refactor:` commit and get one line in its
  description. A change that users would notice, that needs the owner's
  decision, or that is deferred always gets an issue. Before starting new
  work, and when deferring something (a follow-up, an idea outside the
  current task), first search the open issues: when one already covers the
  topic, propose extending it (its body or a comment) instead of a new
  issue. Otherwise propose a new issue to the owner (title and a short
  body). Open or extend only after a yes; never keep work only in notes or
  chat. Pull requests close
  their issues ("Closes #N"). Issue format and triage (only `ready`
  issues are picked up): CONTRIBUTING.md, "Issues and milestones". Issue
  text stays neutral: no names of other programs on the owner's machine.
- These rules live in this file only. `CLAUDE.md` imports it; do not copy
  rules into tool-specific files.
