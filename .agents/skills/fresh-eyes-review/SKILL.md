---
name: fresh-eyes-review
description: Perform an independent, read-only second-session audit of a git diff, branch, or PR for contract preservation, weakened test assertions, security boundaries, and scope containment. Use before merging autonomous agent changes.
---

# Fresh-Eyes PR Review (Read-Only Audit)

Run this skill in a **clean second session** before merging autonomous agent changes. Do not edit files during this audit.

## Review Checklist
1. **Check Integrity:**
   * Were any existing assertions weakened, tests deleted, snapshots blindly updated, diagnostics suppressed, or CI/hook/CODEOWNERS rules relaxed?
   * Do new tests verify authoritative postconditions rather than mocked proxies?
2. **Contract & Invariant Preservation:**
   * Are public APIs, schemas, migrations, and domain invariants preserved (or explicitly authorized)?
   * Are failure paths, timeouts, retries, and partial failures handled cleanly?
3. **Security & Secret Hygiene:**
   * Are untrusted inputs validated at boundaries? Do security checks fail closed?
   * Are secrets, credentials, or debug artifacts absent from the diff?
4. **Scope Containment:**
   * Are all edits strictly scoped to the stated task with unrelated user changes preserved?
5. **Unverified Boundaries:**
   * What was *not* tested or verified, and is the residual risk acceptable?

## Required Output Format
Emit a concise verdict:
* **Verdict:** `SHIP` or `CHANGES REQUIRED`
* **Blocking Findings:** File, line, concrete risk, and required fix (or "None").
* **Non-Blocking Suggestions:** Optional improvements (max 3).
* **Unverified Boundaries:** Any checks or environments not exercised by the diff.
