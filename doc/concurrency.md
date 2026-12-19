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

Start with `spec/Grader.tla` and separate small TLC configurations for safety and progress. Model two learners, competing tabs, several attempts, tied and out-of-order scores, one visible run, two workers, one and two slots, a finite clock around both boundaries and two lease generations. Bound faults and queued actions explicitly. Include duplicate requests, dropped replies, rollback, supervisor crash, delayed messages, expired leases, cleanup failure and an uncertain score response.

Model durable records separately from browser knowledge and live processes. Split admission, commit and acknowledgment. Split claim, start and cleanup. Keep a possible delayed completion even after cleanup. Model the local grade intent separately from Moodle's observed score.

| Property | Failure to look for |
| --- | --- |
| Receipt safety | A receipt without committed bytes and a grading job, a changed receipt on exact retry, or two attempts for one request ID. |
| Window safety | A new acceptance outside the interval, including exactly at close. |
| Execution safety | Two live executions for one job, an occupied slot reused or more live boxes than slots. |
| Result safety | A stale generation wins, a preview posts a grade or the best differs from the maximum committed score. |
| Publication safety | A missing improvement, non-increasing scores, a later event overtaking an uncertain one or two delivery records for one improvement. |
| Progress | An accepted job never reaches a result or explicit review. A pending grade never reaches delivery, reconciliation or review. |

Use [TLC](https://lamport.azurewebsites.net/tla/tools.html) to check invariants, deadlocks and temporal properties in CI. For progress assume time advances, finite outages and arrivals, bounded executions and [fair scheduling](https://lamport.azurewebsites.net/tla/tutorial/session11-2.html) of recovery, eligible work and sending. Model intentional quiescence explicitly. Keep permanent outage scenarios for safety checks.

Run negative controls. Removing the cleanup guard must allow overlapping execution. Removing the generation check must admit a delayed result while a new lease is active. Archive configurations, tool version, command, state counts and counterexample traces. Map each action to its database transaction or supervisor operation and replay the traces in integration tests. A bounded model check cannot establish implementation correctness.

## Regression histories

A planning simulation checked the six completion orders of three attempts scoring 40, 95 and 95. It also checked all 24 orders with a fourth attempt scoring zero. Each callback arrived twice. The window closed after the first completion. In all 30 orders the local grade ended at 95 and only strict improvements followed the first publication. These are simulated outcomes. PostgreSQL, Moodle and TLC have yet to run.

| History | Wrong rule | Required outcome |
| --- | --- | --- |
| Commit R1, lose reply, close, retry same request | Checking the deadline first reports rejection. | Return R1 and retain one grading job. |
| Revoke generation 1, clean up, lease generation 2, receive the delayed completion for 1 | Accepting the first message stores a stale result. | Discard 1 and accept only 2, regardless of delivery order. |
| Finish at 40 while open, close, finish at 95, 95 and 0 | Last result wins and a delayed zero replaces 95. | Queue 40 while open, then 95. Keep all four attempts. |
| A receiver applies 95 followed by 40 | Unordered sends can leave a lower grade. | Resolve 40 before sending 95. Verify Moodle's actual behavior separately. |
