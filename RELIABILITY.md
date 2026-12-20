# RELIABILITY.md

> **Open when:** fixing a recurring defect (2nd+ occurrence in the same area/class), modifying High-risk paths/invariants, or doing authorized reliability hardening.
> **Skip when:** making routine one-off low-risk fixes or mitigating active incidents.
> **Precedence:** Companion to `AGENTS.md`, which governs authority, safety, verification, and scope.

## Codebase is memory
Every recurring agent failure mode should harden the repository itself—via an API refactor, type/schema, path/extension boundary, or lint rule—rather than adding permanent prompt bloat.

## Enforcement mechanism table
Prefer economical **prevention**, then **detection**, then **guidance**. Enforce critical invariants at authoritative boundaries.

| Failure class | Candidate mechanism |
| :--- | :--- |
| Invalid representation | Type, validated constructor, schema |
| Invalid transition | Transition guard, stateful test |
| Concurrent duplicate operation | Atomic uniqueness, idempotency, concurrent integration test |
| Invalid dependency or runtime boundary | Path/extension-encoded boundary (e.g., `.server.*`, `.client.*`, `.hot.*`) + path-targeted lint rule, module visibility |
| Foot-gun API / recurring misuse | Refactor API signature or make invalid states unrepresentable |
| Stale context / workaround comments | Comment-restricting lint rule (allow external-issue URLs only) |
| Incorrect transformation | Example or property-based regression test |
| Cross-system contract mismatch | Contract or integration test |
| Missing delivery or persistence | Authoritative postcondition check |
| Repeated mechanical mistake | Existing formatter, linter, codemod, or script |
| Residual contextual judgment | Concise conditional guidance (last resort—avoid accumulating prompt rules) |

## Admission rule
Add a durable constraint only when all three hold: a significant invariant is at risk or a failure class recurred, a stable contract supports it, and the reliability gain justifies ongoing maintenance and runtime cost.

When adding one:
* Target the demonstrated root cause with the simplest mechanism native to the repo.
* Prove both rejection of representative invalid cases and acceptance of valid cases.
* Keep it scoped to touched modules; propose cross-cutting guards separately.

## Stop conditions
Stop adding constraints when:
* Existing coverage or enforcement is already adequate.
* **Do not pour concrete too early**—keep unstable prototypes loose until user intent and interfaces stabilize.
* The failure mode is speculative or maintenance/runtime cost exceeds expected benefit.
* Enforcement requires inventing new infrastructure or expanding authorized scope.
* You are mitigating an active incident (log deferred debt instead).

## Proposing out-of-scope hardening
When a high-value guard belongs outside task scope (e.g., a new lint rule, schema migration, or cross-module check), do not implement it unprompted. Add a 2–3 line pitch under **Optional next step** in the completion report covering: failure class & risk, proposed native mechanism, and files/cost affected.

## Reassess and retire
Retire or revise constraints—and prompt rules in `AGENTS.md`—when they become obsolete, noisy, redundant with newer models/tooling, or disproportionately expensive. Obtain authorization before removing valid contract checks, and never weaken a contract just to pass tests.
