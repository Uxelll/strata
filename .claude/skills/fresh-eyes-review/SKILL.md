---
name: fresh-eyes-review
description: Perform an independent, read-only second-session audit of a git diff, branch, or PR checking for workaround shortcuts, weakened assertions, unsolicited Markdown/comments, security hygiene, and contract drift.
---

# Fresh-Eyes PR Review (Read-Only Audit)

Run in a **clean second session** before merging autonomous agent changes. Do not modify files during this audit.

## Audit Checklist
1. **No Workaround Shortcuts:** Did the author take a "small diff" hack instead of a principled fix?
2. **Check Integrity:** Were any assertions weakened, tests deleted, snapshots blindly updated, diagnostics suppressed, or CI/hook/CODEOWNERS rules relaxed?
3. **Context Hygiene:** Were any unsolicited Markdown files or explanatory/workaround code comments added (only external-issue URL comments are permitted)?
4. **Contract & Invariant Preservation:** Are public APIs, schemas, path/extension boundaries, and failure paths preserved?
5. **Security & Scope:** Are inputs validated at boundaries, secrets absent, and edits strictly task-scoped?

## Required Output
* **Verdict:** `SHIP` or `CHANGES REQUIRED`
* **Blocking Findings:** File, line, concrete risk, and required fix (or "None").
* **Unverified Boundaries:** Checks or environments not exercised by the diff.
