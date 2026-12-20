# PR06 implementation plan for the Python job runner

[Issue #6](https://github.com/LucasUTNFRD/utn-repl-delta/issues/6) connects the editor to the grading queue in [milestone 2](github-backlog.md#milestones). For every committed PR05 receipt, the runner must eventually produce one durable hidden result or an explicit staff review. It may repeat execution after a crash. Two executions of the same job must never overlap. A visible run produces feedback only.

## Before implementation

Follow the [roadmap landing order](../ROADMAP.md#landing-order-and-dependencies).

1. Confirm the [hosted PR02 workflow](../.github/workflows/tlc.yml) passed on the proposed protocol revision and uploaded `tlc-evidence`. Inspect all eight safety and progress runs and four expected counterexamples. Record the revision, run and artifact. [Local measurements](results/pr02.md) leave this check open.
2. After PR02 lands, [PR03](https://github.com/LucasUTNFRD/utn-repl-delta/issues/3) proves the [pinned Python profile](execution.md) offline on restricted Linux. Independently, PR01 leads to PR04. [PR05](https://github.com/LucasUTNFRD/utn-repl-delta/issues/5) follows both PR04 and PR02 and supplies the durable attempt and hidden job.
3. Start PR06 code, including its first test, after PR03 and PR05 land. Use synthetic accounts. Keep best-score updates and Moodle delivery in PR07.

## State and interfaces

A central dispatcher could claim jobs into a bounded channel and send them to workers. Every handoff would need to account for a lease held while its worker waits or exits. Choose [one long-lived Tokio task per slot](runner.md#one-tokio-task-per-slot). Each idle task pulls one job directly. PostgreSQL holds the only queue, and the same task serializes launches and cancellation through cleanup.

Proposed boundaries in `crates/repldelta-runner/src/` follow the lifecycle of a single claim.

| Owner | Interface and responsibility |
| --- | --- |
| `supervisor` | `serve(pool, slots, shutdown)` holds an exclusive host lock for its full lifetime, from startup reconciliation through the final task join. It owns cancellation and observes every exit through a `JoinSet`. |
| `queue` | Concrete SQLx operations `claim(slot)`, `start(lease)`, `renew(lease)`, `complete(completion)`, `revoke(lease)` and `release(cleanup)` own durable transitions. Distinguish storage errors from an empty poll or stale write. A `Claim` pairs immutable work with a `Lease` containing distinct job, slot and generation IDs plus database expiry. |
| `slot` and `sandbox` | `run_one(claim, sandbox, shutdown)` owns the launcher, child, timers and scratch space. A test double and an Isolate adapter for the PR03 profile implement the same case launch, stop and cleanup operations. Bind verified cleanup to the lease that produced it. |
| `grader` | Pure `compare(rule, observation)` and `score(rule, verdicts)` use the frozen revision. Match `HandIn(AttemptId)` and `Preview` separately. Only a hand-in can yield a scored attempt. A preview yields bounded feedback. Carry the original lease with either completion. |

## One pass through the loop

The action names below refer to [Execution.tla](../spec/Execution.tla). Extend the PR05 schema in `db/migrations/`. Use one lock order, slot then job, and short transactions. Release the connection before process I/O.

1. **Claim.** Reserve a free slot and select a queued job with `FOR UPDATE SKIP LOCKED`. Try hidden jobs first, even after the activity closes. Guard preview selection with a separate `NOT EXISTS` check for queued hidden jobs in the claim statement. A locked hidden row still counts. Increment the generation, bind job to slot, set database expiry and commit. On an empty poll release the reservation and back off up to a cap. Launch only after confirmed commit.
2. **Start.** Before every case verify the active job, slot, generation and live lease against PostgreSQL. Run cases sequentially in fresh PR03 boxes using the submitted bytes and pinned profile. Pass one input to the program. Keep expected answers, other cases and credentials outside. Renew only a matching, live lease while writing input, draining both streams within limits and enforcing deadlines.
3. **Finish.** Reap the process tree, verify an empty cgroup and remove private scratch after each case. Compare bounded output in the trusted grader. A wrong answer, program error or confirmed student limit violation is a verdict. Missing isolation, failed accounting or a broken toolchain interrupts the job. Infrastructure faults never earn zero.
4. **Complete.** After locking, check ownership, running phase and expiry against the database clock. Require verified cleanup and exactly one matching update. Store the winning generation and one result unique by hidden job, or only visible feedback, and free the slot in the same transaction. The model's `grades` set represents accepted hidden results here. PR07 extends this transaction with the best score and ordered delivery event.

## Failure and recovery

Before launch, derive each slot's host-local Isolate box and cgroup identities from its stable slot ID. On startup, reconcile every slot's database assignment with those identities and private scratch before enabling claims. This finds an orphan even if the supervisor died immediately after launch, before recording the child handle.

| Event | Required behavior |
| --- | --- |
| Delayed or duplicate completion | A failed ownership check changes nothing. Discard the old message. Never free a newer owner's slot. After a lost commit reply, reread the durable job, slot and result before deciding whether any transition remains. |
| Expiry, renewal failure or shutdown | Block new launches locally. Revoke the assignment by moving the slot to cleaning. Stop the entire tree even if PostgreSQL is unavailable. Keep the slot unavailable until durable state and cleanup agree. On shutdown stop polling, signal and join all tasks. |
| Panic or supervisor crash | Before cleanup, confirm that the previous task and its launcher can no longer start a box. Join the task on a live supervisor and check for surviving launchers on restart. Quarantine the slot if this cannot be confirmed. Otherwise stop the tree and verify cleanup as usual. |
| Stop and release | After verified cleanup atomically free the slot and requeue the job on its first interruption. Route a second interruption to review, matching the model's two-generation bound. Preserve the original attempt. |
| Quarantine | If cleanup cannot be verified, quarantine the slot and flag its job for review. When every slot is quarantined, route queued work to review. A temporarily offline runner leaves queued work intact. |

## Delivery and proof

1. **First slice for implementation.** Use one slot, a migrated disposable PostgreSQL database and a scripted sandbox. Seed a PR05 receipt with one hidden job and a known case. Drive a single claim through completion, then replay its message. Assert one launch using the exact frozen source, cleanup before release, one matching result, a free slot, an empty next poll and an unchanged receipt. This test runs without sandbox privileges or an editor.
2. **Replay the protocol.** Race two slots on separate connections. For the [delayed worker](concurrency.md#hand-replays), hold generation one's completion, expire its lease, clean up and reclaim the job. After generation two's process exits but before its result commits, deliver the older message. Assert that the second lease stays active with no result, then commit generation two exactly once. Force a crash with a live child, failed cleanup, lost commit reply and retry exhaustion. Check `ExecutionSafety` by recording live jobs and slots, `ResultSafety` by inspecting winning generations and feedback, and `ExecutionProgress` by draining finite work after faults end. Repeat with one and two slots.
3. **Prove the real boundary.** On the restricted host repeat the PR03 correct, timeout and output-flood fixtures. Kill the supervisor during execution and restart it. Verify no surviving tree, scratch data or overlap, and one winning result. Disable the sandbox and verify execution stops with no score.
4. **Connect the editor.** Reserve database connections and memory for admission. Limit pending previews to one per learner and activity and supersede or refuse excess work. Hold the only queued hidden row locked and verify that a competing slot defers the preview. Open the frozen revision only if the reference passes and the known-wrong solution fails. Run a passing visible example, then hand in a solution that fails a hidden case. Check that preview feedback cannot create a grade and that browser responses and logs omit hidden case data, output and timings.

For Rust changes follow the [SQLx checks](runner.md#postgresql-across-the-workspace) and run `./ci/check` from the repository root. Run `./ci/tlc` for model changes. Measure current main first, then [compare stopped, one-slot and higher-concurrency runs](evaluation.md) under matched conditions. Reject lost eligible attempts, overlap, warm Python preview p95 above 3 seconds outside bursts or burst receipt p95 above 1 second. Archive evidence in `doc/results/` and review the interactions with the project owner before merge.
