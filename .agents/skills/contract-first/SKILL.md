---
name: contract-first
description: Define explicit Requires/Ensures contracts, domain invariants, failure/recovery paths, and authoritative boundary tests before editing code. Use for High-risk tasks, public APIs, schemas, migrations, auth, billing, persistence, or stateful workflows.
---

# Contract-First Workflow

Use this workflow before writing implementation code on High-risk tasks or contract-bearing changes.

## Step 1: State the Human-Legible Contract
Before editing, write a concise 4-part contract in your plan or PR description:
* **Requires (Preconditions):** Valid input shapes, auth/permission state, and caller obligations.
* **Ensures (Postconditions):** Exact state changes, return guarantees, and side-effect boundaries.
* **Invariants:** Properties that must remain true before, during, and after execution (e.g., non-negative balances, monotonic state transitions, idempotency).
* **Failure & Recovery Paths:** Explicit behavior on invalid input, timeouts, retries, partial failures, and rollback.

## Step 2: Encode in the Strongest Economical Native Mechanism
Prefer compile-time and boundary enforcement over comments or runtime hope:
* **Representation:** Strong types, branded/validated constructors, or runtime schemas at system boundaries.
* **State & Persistence:** Explicit transition guards, database constraints, transactions, and atomic uniqueness/idempotency keys.
* **Scope:** Keep new guards scoped to touched modules; propose cross-cutting refactors separately.

## Step 3: Prove Rejection and Acceptance at Authoritative Boundaries
* Write tests derived directly from the contract—not implementation mirrors.
* Demonstrate **rejection** of representative invalid inputs/transitions and **acceptance** of valid ones.
* Verify postconditions at authoritative boundaries (persisted state, reloads, retries, user-visible outcomes) rather than mocks alone.
* Use existing property-based or stateful testing tools when suited to the failure mode.

## Step 4: Report Unverified Boundaries Explicitly
In your completion report, clearly separate:
* What the contract and tests proved.
* Any unverified boundaries (external services, hardware/OS assumptions, skipped suites) and their residual risks.
