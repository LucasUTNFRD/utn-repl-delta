# What a receipt guarantees

A receipt identifies the exact source the server accepted. It remains valid if the browser disconnects, the runner stops or Moodle is unavailable. Keep every deliberate hand-in. Publish the first score and each improvement as soon as grading produces it, even during the exam.

## Records and ownership

| Record | Identity and contents | Owner |
| --- | --- | --- |
| Activity | [LTI binding](moodle-seb.md), immutable problem revision, test set, language profiles, grade scale and UTC window | Instructor |
| Draft | Activity, learner, language, source and revision counter | Editor, with a check against the previous revision |
| Attempt | Unique activity, learner and request ID together, source bytes, digest, language, profile, revision and admission time | Admission transaction |
| Job | Visible run or hidden grading, immutable input reference, status, generation, lease and slot | Runner supervisor |
| Result | Unique grading job, winning generation, verdict and points | Completion transaction |
| Best grade | One row per learner and activity, winning attempt, points and publication sequence | Completion transaction |
| Pending grade | Unique learner, line item and sequence together, target, payload, delivery state and retry time | Grade sender |

## Deadline and lost replies

The proposed window is `opens_at <= admitted_at < closes_at`. Use PostgreSQL [statement_timestamp()](https://www.postgresql.org/docs/current/functions-datetime.html) at the start of the admission statement, after receiving and validating the complete request. A transaction can start earlier. A commit can finish later. A click or partial upload before closing gives no guarantee. Show the server deadline in local time and return UTC in the receipt. Synchronize and monitor the database clock.

1. Give each deliberate hand-in a new request ID. Keep it through double clicks and transport retries. Authenticate the learner and enforce the [exam gate](moodle-seb.md). Return the original receipt on an exact committed retry, even after closing. Reject reuse of the ID with different content.
2. For new work, evaluate the window and insert the attempt in one statement. Enforce uniqueness on the scoped request ID. Resolve conflicts in a fresh [Read Committed statement](https://www.postgresql.org/docs/current/transaction-iso.html). Two different IDs create two attempts, even with identical source.
3. In the same transaction store the source, pinned revision and exactly one hidden grading job. Only after the outer commit succeeds, return the attempt ID, admission time, language, revision and source digest. Never await a sandbox or Moodle call here.
4. On an unknown commit outcome show "Checking hand-in". Look up the receipt under the same identity before retrying. A request still in flight can commit after a lookup. Poll for its outcome and keep the same request ID. A closed window forbids any new acceptance.

Use logged tables with [synchronous commit, fsync and full-page writes](https://www.postgresql.org/docs/current/runtime-config-wal.html). Verify [storage flush guarantees](https://www.postgresql.org/docs/current/wal-reliability.html). Local durability covers restart with intact reliable storage. Losing the disk can lose acknowledged work. If the institution requires surviving that loss, add a synchronous standby in another failure domain and retest before claiming that guarantee. Test off-host backup restoration separately.

## Running code under a bounded supervisor

Use one supervisor per runner host, initially one host. Reserve database connections and memory for admission. Use a finite set of execution slots. Keep at most one pending visible run per learner and activity. Prefer accepted attempts under pressure. A visible run can be refused or superseded without blocking a hand-in.

| Transition | Required evidence before the change |
| --- | --- |
| Queued to leased | Reserve a free slot and claim the next job in a short transaction using [row locks and SKIP LOCKED](https://www.postgresql.org/docs/current/sql-select.html). Increment its generation and set an expiry. Commit before starting work. |
| Leased to running | Only the supervisor can launch a box. It verifies the current job, slot, generation and live lease. Serialize start and cancellation for that slot. |
| Running to complete | Confirm the process tree has ended. Only a matching, unexpired generation can write a result. Check ownership under lock at completion. Visible runs can write only visible feedback. |
| Expired or interrupted to cleaning | Revoke the generation. Fence off the old launcher, stop its processes and verify the [cgroup is empty](https://docs.kernel.org/admin-guide/cgroup-v2.html) before reuse. Reconcile orphaned slots on restart. |
| Cleaning to queued or review | Requeue only after verified cleanup. Quarantine an uncertain slot. Stop retrying repeated infrastructure failures and preserve the source for staff review. |

An expired lease alone cannot stop a process. A generation check alone cannot prevent simultaneous executions. Both cleanup and conditional writes matter. Release normal slots only after cleanup too. A crash can cause another execution of the same job. The attempt and accepted result remain unique.

## Best grade while the exam is open

For a hidden result, create the learner's grade row if necessary and [lock that row](https://www.postgresql.org/docs/current/explicit-locking.html). In one transaction, confirm the job generation, store the result, compare points on the frozen scale and mark the job complete.

- For the first score, including zero, set the best and append the first delivery record in the same transaction. No attempt means no grade.
- For a strictly higher score, update the best and append the next numbered delivery record in that transaction. Never discard intermediate improvements during an outage.
- Keep lower scores and ties in the history. For ties, prefer the earliest admission time, then the smallest attempt ID. Changing the winning attempt alone sends no grade.

The [grade sender](moodle-seb.md) takes the oldest unresolved record for that learner and line item immediately after commit. Closing stops new hand-ins. Finish earlier jobs and deliver improvements after closing too. If a delivery needs staff review, mark later events for the same learner and line item as blocked for review. Other learners continue independently.

## Mandatory TLA+ model before running student code

### Run the bounded checks

Require [PR02](../ROADMAP.md#pr02-check-the-protocol-in-tla) in CI before implementing the runner or hand-in path. Run `./ci/tlc` from the repository root. Use Linux with JDK 21 as in CI, Python 3.11 or later and `curl`. The script downloads TLA+ tools v1.8.0 and verifies the pinned SHA-256 digest. For an offline run, use `TLA2TOOLS_JAR=/path/to/tla2tools.jar ./ci/tlc`. The same digest check applies.

Find each run under `target/tlc/` or set `TLC_REPORT_DIR` to choose another parent directory. CI archives the inputs, commands and TLC output, including state counts and failing traces. Compare elapsed time and Linux peak child memory with the [first bounded run](results/pr02.md).

TLC explores three state spaces separately. Admission produces an immutable job per attempt. Execution starts with jobs already queued. Publication takes successful hidden completions in any order. The result write in execution and the grade update in publication describe parts of the **same transaction**. Splitting the models keeps each search small. It leaves the database boundaries, process isolation and actual Moodle behavior for integration tests.

### Admission

The [receipt configuration](../spec/Receipt.cfg) checks [two competing tabs](../spec/Grader.tla) for one activity with a fixed profile. The tabs can repeat a request, change its source, submit the same source under another ID or use different learners. Equal `sourceBytes` values represent identical source bytes.

The model separates admission, commit and acknowledgment. Each tab can experience at most one fault, either a rollback before commit or a lost reply after commit. TLC checks the admission window, one job per attempt and receipt consistency after a retry.

| Action | Operation |
| --- | --- |
| `Tick` | Advance database time from 0 through 4. The window opens at 1 and closes at 3. |
| `Admit`, `Outside` | Capture statement time for a new request or reject it outside the window. |
| `Commit` | Persist the attempt and its job atomically. Prepare a reply. |
| `Resolve` | Read an existing attempt after a retry or uniqueness conflict. Compare the source and return the original receipt or a conflict. |
| `Retry`, `Acknowledge` | Roll back a pending transaction or lose a prepared reply and retry. Acknowledgment records browser receipt. |
| `Done` | Allow idle steps after both tabs finish and time reaches 4. |

### Execution

[Execution](../spec/Execution.tla) starts with two hidden jobs and one preview. Two workers compete for [one slot](../spec/Execution1.cfg) or [two slots](../spec/Execution2.cfg). The first fault can expire one lease or crash the supervisor across all active slots. Each affected job can run once more. If its second lease expires, it goes to review after cleanup. Expiry stands for the database lease check, without modeling elapsed seconds or renewals.

| Action | Operation |
| --- | --- |
| `Claim`, `Start` | Reserve a worker and free slot, preferring queued hidden jobs. Increment the generation. Launch the box in a separate step. |
| `Finish`, `Complete` | End the process and retain its message. Under lock, require an empty slot and a matching job and generation on the active lease. Commit hidden results to grades and preview results to feedback, then release the slot. Messages can still arrive after reuse. |
| `Expire`, `Crash`, `Restart` | Fence the interrupted lease and enter cleanup. A crash also pauses the supervisor until restart. Neither revocation nor restart removes live processes. |
| `Stop`, `Release` | Stop the process tree. Verify the slot is empty before reuse and requeue within the retry limit. |
| `Quarantine`, `ReviewUnrunnable` | If cleanup fails, isolate the occupied slot and flag its job for review. Route queued work to review if all slots are quarantined. |

### Publication

[Publication](../spec/Publication.tla) follows one learner and line item. Attempts 1 through 4 score 40, 95, 95 and 0 in admission order. Smaller IDs stand for earlier admission with ties broken by ID. TLC explores all completion orders, with at most one duplicate callback, one lost response and one outage. The model assumes a single sender and no external edits to the grade.

| Action | Operation |
| --- | --- |
| `Result`, `Improve`, `Keep` | Record a result once and append an event for the first score or a strict increase. A tie can change the winner alone. |
| `Duplicate`, `Close` | Ignore a repeated callback. Closing the window leaves accepted work and delivery eligible. |
| `Send`, `Apply`, `Acknowledge` | Select the oldest unresolved event. Moodle applies its score. A separate acknowledgment advances the settled prefix. |
| `LoseReply`, `Reconcile`, `Review` | Lose contact before or after remote application. Resume only after a matching readback. Escalating an unresolved head puts the entire remaining stream under review. |
| `Outage`, `Recover` | Pause and resume remote delivery. Local results continue to commit. |

### What TLC checks

| Property | Failure to look for |
| --- | --- |
| Receipt safety | A receipt without committed bytes and a grading job, a changed receipt on exact retry, or two attempts for one request ID. |
| Window safety | A new acceptance outside the interval, including exactly at close. |
| Execution safety | Two live executions for one job, an occupied slot reused or more live boxes than slots. |
| Result safety | A stale generation wins, a preview posts a grade or the best differs from the maximum committed score. |
| Publication safety | A missing improvement, non-increasing scores, a later event overtaking an uncertain one or two delivery records for one improvement. |
| Progress | An accepted job never reaches a result or explicit review. A pending grade never reaches delivery, reconciliation or review. |

[TLC](https://lamport.azurewebsites.net/tla/tools.html) checks deadlocks with explicit idle steps at completion or during an outage. Safety allows permanent outages. The progress configurations add [weak fairness](https://lamport.azurewebsites.net/tla/tutorial/session11-2.html) to the combined state-changing steps. With finite work and bounded faults, other actions eventually run out. Time must advance, tabs finish, outages end and jobs and deliveries reach a disposition. This argument would need revisiting for an unbounded stream of arrivals or retries. Review can satisfy progress without a score reaching Moodle.

The suite changes one guard at a time in temporary copies. It requires a `WindowSafety` violation for inclusive closing, `ExecutionSafety` for overlapping boxes after premature release, `ResultSafety` for accepting an old generation and `PublicationSafety` for publishing a non-improvement.

## Hand replays

These are synthetic walkthroughs of the transition rules. Repeat them against the admission transaction in PR05, the supervisor in PR06 and the grade sender in PR07.

1. **Lost receipt.** Advance to 1. Tab 1 admits Alice's request 1 with source `x` and commits attempt 1 with job 1. Lose the reply and reset the tab for its one retry. Advance through 2 to 3. The key already exists, so neither new admission nor outside-window rejection applies. Resolve the identical source and acknowledge attempt 1. Its admission time is still 1. The database still holds one job.
2. **Delayed worker.** Claim job 1 in the only slot, start generation 1 and finish its process. Hold its completion message. Expire the lease and release the empty slot. Reclaim job 1 as generation 2, start it and finish its process. Both messages now exist. Try the older one first. The slot is empty and the job matches, but generation 1 fails the conditional write. The lease stays active with no result. Accept generation 2 once and release the slot.
3. **Out-of-order grades.** Four attempts were admitted before close. Finish the 40 first and send event 1. Moodle applies 40 but the reply is lost. Close the window. Finish the later of the two 95s, appending event 2. Finish the earlier 95, changing only the tie winner, then finish the zero. All four results remain. Event 2 still waits. Read back 40, reconcile event 1, then send and acknowledge 95. The local best and the observed grade now agree.

## Regression histories

A planning simulation checked the six completion orders of three attempts scoring 40, 95 and 95. It also checked all 24 orders with a fourth attempt scoring zero. Each callback arrived twice. The window closed after the first completion. In all 30 orders the local grade ended at 95 and only strict improvements followed the first publication. PostgreSQL and Moodle still need integration tests.

| History | Wrong rule | Required outcome |
| --- | --- | --- |
| Commit R1, lose reply, close, retry same request | Checking the deadline first reports rejection. | Return R1 and retain one grading job. |
| Revoke generation 1, clean up, lease generation 2, receive the delayed completion for 1 | Accepting the first message stores a stale result. | Discard 1 and accept only 2, regardless of delivery order. |
| Finish at 40 while open, close, finish at 95, 95 and 0 | Last result wins and a delayed zero replaces 95. | Queue 40 while open, then 95. Keep all four attempts. |
| A receiver applies 95 followed by 40 | Unordered sends can leave a lower grade. | Resolve 40 before sending 95. Verify Moodle's actual behavior separately. |
