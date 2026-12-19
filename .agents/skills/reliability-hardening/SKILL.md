---
name: reliability-hardening
description: Convert recurring defects or high-risk invariant breaches into one durable, scoped executable constraint following RELIABILITY.md. Use on the 2nd+ occurrence of a bug class or authorized reliability work; skip during active incidents.
---

# Reliability Hardening Workflow

Apply this workflow alongside `RELIABILITY.md` when fixing a recurring defect (2nd+ occurrence in the same class/area) or performing authorized reliability hardening. **Skip during active production incidents**—ship minimal mitigation first and log deferred debt.

## Step 1: Classify the Root Failure Class
Open `RELIABILITY.md` and map the defect to its root failure class (not its surface symptom):
* Invalid representation -> Type, validated constructor, schema
* Invalid transition -> Transition guard, stateful test
* Concurrent duplicate operation -> Atomic uniqueness, idempotency, concurrent integration test
* Invalid dependency direction -> Module visibility, architecture check
* Incorrect transformation -> Example or property-based regression test
* Cross-system contract mismatch -> Contract or integration test
* Missing delivery or persistence -> Authoritative postcondition check
* Repeated mechanical mistake -> Existing formatter, linter, codemod, or script
* Residual contextual judgment -> Concise conditional guidance (last resort)

## Step 2: Apply the Admission Rule & Stop Conditions
Proceed **only** if all three hold:
1. A significant invariant is at risk or a failure class recurred.
2. A stable contract supports the constraint.
3. Reliability gain justifies ongoing maintenance and runtime cost.

**Stop immediately** if existing coverage is adequate, the failure mode is speculative, the contract is unstable, cost exceeds benefit, or enforcement requires inventing new infrastructure.

## Step 3: Implement One Scoped Native Guard
* Add the simplest mechanism native to the repository inside touched modules.
* Prove both **rejection of invalid cases** and **acceptance of valid cases**.
* Run `./scripts/verify.sh` to confirm zero regressions.

## Step 4: Pitch Out-of-Scope Hardening Separately
If the right guard belongs outside task scope (e.g., new lint rule, schema migration, cross-module check), do not implement it unprompted. Include a 2–3 line pitch under **Optional next step** covering: failure class & risk, proposed native mechanism, and files/cost affected.
