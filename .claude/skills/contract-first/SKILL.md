---
name: contract-first
description: Apply an Exploration vs. Hardening Gate before coding, then define executable contracts (types, schemas, preconditions/postconditions, path/extension boundaries) and authoritative boundary tests. Use for High-risk tasks, public APIs, schemas, migrations, auth, billing, persistence, or stabilized workflows.
---

# Contract-First Workflow

## Step 0: Exploration vs. Hardening Gate (Do Not Pour Concrete Too Early)
Before locking down rigid contracts, classify the stability of the interface:
* **Exploratory / Unstable Prototype:** Keep ceremony light. Articulate clear user intent in 2–4 bullets, validate the UX or core idea quickly, and avoid premature abstractions or rigid schemas that will be thrown away.
* **Stabilized or High-Risk Interface** (public APIs, schemas, migrations, auth, billing, persistence, concurrency): Proceed through Steps 1–3 below to lock intent into executable contracts.

## Step 1: Define Executable Contracts
State clear user intent and encode it in the strongest economical native mechanism:
* **Preconditions & Postconditions (Requires / Ensures):** Explicit input shapes, auth/permission state, return guarantees, and side-effect boundaries.
* **Domain Invariants:** Properties that must always hold (non-negative balances, monotonic state transitions, idempotency) encoded via types, validated constructors, schemas, or DB constraints.
* **Path / Extension Boundaries:** Separate runtime or performance domains into explicit file paths/extensions (e.g., `.server.*`, `.client.*`, `.hot.*`) paired with path-targeted lint rules.
* **Failure & Recovery Paths:** Explicit behavior on invalid input, timeouts, retries, partial failure, and rollback.

## Step 2: Implement Without Workaround Hacks
* Implement the principled fix directly against the contract—never use "minimal diff" as an excuse to ship a hack or explanatory workaround comment.
* Keep changes task-scoped; propose cross-cutting refactors separately.

## Step 3: Verify Authoritative Postconditions
* Derive tests from the contract, proving both rejection of invalid cases and acceptance of valid cases.
* Verify authoritative boundaries (persisted state, reloads, retries, user-visible outcomes) rather than mocks alone.
* Report any unverified boundaries and residual risks explicitly.
