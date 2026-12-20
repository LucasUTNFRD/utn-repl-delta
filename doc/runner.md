# Rust runner and grader

**Design for the pilot.** PostgreSQL queues each hand-in with an immutable copy of the student's source. A student can receive a receipt while every slot is busy or the runner is offline. One job covers all hidden cases for that attempt. A separate preview job runs only the visible cases.

The [roadmap](../ROADMAP.md#pr02-check-the-protocol-in-tla) requires the full PR02 checks in CI before implementing the runner or hand-in path. PR03 tests Python offline. PR06 connects the runner to the PR05 queue. The [PostgreSQL conventions](#postgresql-across-the-workspace) also apply to PR01, which can proceed independently.

## One Tokio task per slot

Run one supervisor per restricted Linux host. Use Tokio's multithreaded runtime for asynchronous database, timer and process I/O. The supervisor owns a [`JoinSet`](https://docs.rs/tokio/latest/tokio/task/struct.JoinSet.html) of long-lived slot tasks and observes every exit. Each task owns its launcher, child handles and scratch space. PostgreSQL coordinates claims. Tasks share no mutable scheduler state in memory.

Start with one slot. Increase the count only when the [capacity rehearsal](evaluation.md#measurement-and-decisions) shows that the profiles fit alongside admission work. Keep transactions short, including each lease renewal. Never hold a database lock or transaction across process I/O.

1. **Claim.** An idle slot polls PostgreSQL with bounded backoff. Prefer accepted attempts under pressure. Keep at most one pending preview per learner and activity. In a short transaction, reserve the slot and select an eligible job with `FOR UPDATE SKIP LOCKED`. Increment its generation, set the lease expiry and commit. Release the connection before starting a process.
2. **Run.** The slot task serializes launch and cancellation. Check the job, slot, generation and live lease before each launch. Use [`tokio::process::Command`](https://docs.rs/tokio/latest/tokio/process/) with fixed arguments. While the child runs, write stdin, drain both output streams within byte limits, monitor deadlines and renew the lease. Run cases sequentially.
3. **Finish.** After each box, reap the child, verify an empty cgroup and remove private scratch data. Once grading ends, lock the job row. Update it only for the current, unexpired lease. Require exactly one affected row before writing the result in that transaction. A zero count means the worker must discard its completion. Release the slot only after verified cleanup.

On shutdown, stop claiming and signal the slots with a [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html). Join each task and inspect its result. Dropping the `JoinSet` aborts its tasks and can leave a [child process running](https://docs.rs/tokio/latest/tokio/process/#droppingcancellation).

On interruption or lease loss, prevent further launches, revoke the generation and stop the entire process tree. Reconcile abandoned slots after a task panic or supervisor restart. Follow the [cleanup protocol](concurrency.md#running-code-under-a-bounded-supervisor) before requeueing a job or reusing a slot. Quarantine a slot if cleanup cannot be verified.

## What runs inside the sandbox

Use [Isolate with cgroup v2 and pinned Nix profiles](execution.md) for the first trial. Prebuild the toolchains on a trusted machine. Keep verified closures locally for offline execution and regrading. The runner needs neither NixOS nor a Docker image per language.

For compiled profiles, build once per execution of the job in a fresh box. After the build processes exit, copy only the expected regular file within the artifact size limit. Keep that file in private storage for this job. Treat it as untrusted and expose it read-only to each case. Discard it after the job. Share only the immutable toolchains across submissions.

Give each case a fresh box with the program and one input. Keep expected answers and credentials outside. The trusted Rust grader compares bounded output and applies the frozen scoring rule. Return bounded feedback for visible cases. Keep hidden inputs, output, individual verdicts and timings private.

## Rust types and errors

Use short names that describe the operation, such as `claim`, `run_case`, `compare` and `finish`. Keep comparison and scoring pure. Pass the frozen rules and observed output directly.

| Decision | Rust representation |
| --- | --- |
| Which execution owns the slot? | A `Lease` groups distinct `JobId`, `SlotId` and `Generation` newtypes with the expiry. PostgreSQL decides whether it is still valid. |
| Which result can affect a grade? | Match `Preview` and `HandIn` exhaustively. Only a hand-in carries an `AttemptId`. The grade writer accepts a scored attempt. A preview returns `Feedback`. |
| Did the program fail or did the runner fail? | Use `Result<Verdict, RunError>`. A wrong answer, compile error or confirmed student limit violation is a verdict. A missing toolchain or failed sandbox requires retry or staff review. |

Derive [`thiserror::Error`](https://docs.rs/thiserror/latest/thiserror/) for typed errors. Preserve the cause for operators. Match variants to choose recovery and expose only safe messages to students. Infrastructure failures never earn zero.

Inject a dependency through a generic parameter when another implementation helps test behavior. For example, a slot can accept `S: Sandbox` so a test can delay a completion or fail cleanup. Use the concrete Isolate adapter in production. Keep SQLx transactions concrete and test races against PostgreSQL.

## PostgreSQL across the workspace

Use versioned SQL migrations in `db/migrations/` as the schema source for all services. Prefer static [`sqlx::query!`](https://docs.rs/sqlx/latest/sqlx/macro.query.html) and [`sqlx::query_as!`](https://docs.rs/sqlx/latest/sqlx/macro.query_as.html) calls with bound values and explicit columns. Decode rows into validated domain types at the database boundary. Keep SQLx types there.

The proposed [SQLx CLI workflow](https://github.com/transact-rs/sqlx/blob/main/sqlx-cli/README.md) starts with the first database queries.

1. Point `DATABASE_URL` at a disposable PostgreSQL database. Apply the schema with `sqlx migrate run --source db/migrations`.
2. Run `cargo sqlx prepare --workspace -- --all-targets --all-features` and commit the root `.sqlx/` metadata with the queries and migrations.
3. In CI, migrate a fresh database. Run `cargo sqlx prepare --check --workspace -- --all-targets --all-features` online to catch stale metadata. Compile the same targets and features separately with `SQLX_OFFLINE=true` to verify that the committed metadata suffices.

The macros catch missing columns and incompatible types against the prepared schema. They cannot prove that a bound value is non-null. Check inferred nullability on outer joins and avoid type overrides that defer failures to runtime. Use database constraints and real concurrency tests for the [transaction guarantees](concurrency.md).

- **Admission.** Enforce a unique request ID per learner and activity. Commit the exact source, pinned revision and one hidden job per attempt together. A matching retry recovers the same receipt. Reject conflicting reuse of the ID.
- **Grading in PR06.** Execute the cases and record one result per grading job. Enforce uniqueness on the job ID. Previews can write only visible feedback.
- **Publication in PR07.** Extend the result transaction to lock the learner's grade row for that activity. Commit the result, any new best and its ordered delivery record together. Queue the first score even when it is zero. Only strict improvements produce later records. The separate [grade sender](moodle-seb.md#grade-delivery-after-logout) contacts Moodle after commit.
- **Recovery.** Replay the PR02 traces against PostgreSQL and the supervisor. Check concurrent claims, a delayed completion after cleanup and a lost commit reply. A job may execute twice after a crash. Only one result can win.
