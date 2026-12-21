---
name: reliability-hardening
description: Convert recurring agent or codebase failure modes (2nd+ occurrence) into one durable, scoped executable constraint following RELIABILITY.md—preferring foot-gun API refactors, path-encoded boundary lints, and comment-banning lints over prompt bloat.
---

# Reliability Hardening Workflow

Use alongside `RELIABILITY.md` on the 2nd+ occurrence of a bug class or authorized reliability work. **Skip during active production incidents.**

## Step 1: Classify the Root Failure Class
Map the defect to its root cause in `RELIABILITY.md`:
* **Foot-gun API / recurring misuse:** Refactor the API signature or make invalid states unrepresentable.
* **Invalid dependency or runtime boundary:** Encode the boundary in file paths/extensions (`.server.*`, `.client.*`, `.hot.*`) + a path-targeted lint rule.
* **Stale context / workaround comments:** Enforce a comment-restricting lint rule (allowing external-issue URLs only).
* **Representation, transition, concurrency, or persistence flaws:** Add types, schemas, transition guards, atomic uniqueness, or authoritative postcondition tests.

## Step 2: Check Admission Rule & Stop Conditions
* Proceed only if a significant invariant is at risk or recurred, the contract is stable (do not pour concrete on unstable prototypes), and benefit justifies maintenance cost.
* Stop if existing coverage is adequate, the failure is speculative, or enforcement requires inventing new infrastructure.

## Step 3: Implement & Prove
* Add one scoped native guard inside touched modules, prove rejection of invalid cases and acceptance of valid cases, and run `./scripts/verify.sh`.
* Pitch out-of-scope repo-wide guards concisely under **Optional next step** in your completion report.
