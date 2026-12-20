## What

<!-- What changes and why, in a few lines. Link the issue it closes: "Closes #123". -->

## How it was tested

<!-- Tick what applies and add details. -->

- [ ] `.\scripts\check.ps1` passes (fmt, clippy, test, doc, docs)
- [ ] New or changed behaviour has tests (protocol bytes inline with a `// capture:` comment)
- [ ] Checked on real hardware: <!-- device, connection (cable or receiver), what was tried -->
- [ ] UI change: screenshots in en and pl (`.\scripts\screenshots.ps1`)

## Checklist

- [ ] Follows CONTRIBUTING.md, including "Code style (one voice)"
- [ ] Commits follow Conventional Commits; review fixes are folded into their commits
- [ ] Every new UI text is in both `en.rs` and `pl.rs`
- [ ] Protocol facts are written with sources in `docs/protocols/<vendor>.md`; no code copied from other projects
- [ ] No serial numbers or unit IDs in code, logs, captures or screenshots
- [ ] Docs updated where behaviour changed
