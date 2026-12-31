---
name: mygearpanel-review
description: Review a MyGearPanel pull request (by number) or the current branch before a pull request, checking for bugs and against the project's own rules (layers, Stay light, devices and protocol sources, texts, commits, docs). Use when asked to review a pull request or a branch in this repository.
---

# MyGearPanel review

Argument: a pull request number, or nothing to review the current branch
against `origin/main`.

1. Read `docs/REVIEWING.md` (path from the repository root) in full. It holds
   the procedure, the checklist and the form of the report.
2. Follow it step by step. Open the rule sections it links to for every area
   the change touches; do not review from memory. For a change of the UI read
   `docs/BUILDING_A_PAGE.md` and `docs/DESIGN.md`.
3. Report in the chat in the language the owner uses; everything that goes to
   GitHub is in English. The report has one line for every area of the
   checklist.

Never post to GitHub, change code or run code from a pull request without the
owner's yes.
Never approve a pull request, request changes, merge or close it: a review is
always of type `COMMENT`.
