# GitHub backlog for the Rust and Moodle prototype

This backlog tracks the [Rust and Moodle roadmap](../ROADMAP.md) at local commit `6c986d7`. Use one issue per planned change. The `PR01` through `PR13` references identify roadmap entries until GitHub assigns issue numbers. Leave dates and assignees unset until the project sets them.

## Milestones

| GitHub milestone | Issues | Completion criteria |
| --- | --- | --- |
| 1. Moodle launch and verified execution foundations | PR01, PR02, PR03 | A signed Moodle launch and test grade work. TLC checks the concurrency protocol. A pinned Python fixture runs offline in isolation. |
| 2. End-to-end Python grading | PR04, PR05, PR06, PR07 | A learner edits and submits from Moodle, recovers a durable receipt, and sees score improvements in one grade column. |
| 3. Supervised six-language UTN Delta pilot | PR08, PR09, PR10 | Both native SEB clients pass. All six language profiles pass on two hosts. The rehearsal records the largest passing cohort and proves restore. |
| 4. Browser IDE and university distribution | PR11, PR12, PR13 | The IDE and optional Moodle block pass acceptance checks. A second site installs and verifies the packaged release. |

Treat the roadmap's measurements as provisional acceptance targets. Record the baseline, setup and observed results with each implementation change. Arrange project owner review for learner, instructor or administrator interactions covered by PR04 through PR09 and PR11 through PR13.

## Issues

### PR01 · Implement the Rust LTI 1.3 adapter

**Milestone** 1. Moodle launch and verified execution foundations

**Depends on** None

Register the Rust tool in test Moodle and open a signed launch in the existing tab. Implement manual registration, OpenID Connect state and nonce, resource link validation, OAuth client credentials, and Assignment and Grade Services score and result requests. Use maintained libraries for signature verification and signing. [Stack decision](stack.md) · [End-to-end setup](end-to-end.md)

- [ ] The Linux Moodle and Playwright scenario opens the top-level tool in the same tab without a second login or custom plugin.
- [ ] Reject invalid signatures, changed targets, replayed state or nonce, unknown deployments and unauthorized grade operations. Verify key rotation.
- [ ] After closing the browser, send synthetic scores of 40 and 95 and inspect the same Moodle grade column as the instructor.
- [ ] Arrange the empty launch-page check on physical Windows and macOS SEB. Record its status for PR08.
- [ ] Compare a launch and durable sample write with a plain handler. Flag combined web and sender memory above 256 MiB or p95 acknowledgment above 1 second at 150 clients.

### PR02 · Model receipt, execution and grade delivery in TLA+

**Milestone** 1. Moodle launch and verified execution foundations

**Depends on** None

Check the [concurrency protocol](concurrency.md) before implementing admission or the job supervisor. Add a reproducible TLC job to CI.

- [ ] Check invariants, progress assumptions and deadlocks with one and two execution slots. Archive configurations and traces.
- [ ] Removing each cleanup, generation or best-score guard independently produces a counterexample.
- [ ] Read through traces for a lost receipt, a delayed worker and out-of-order grades against the transition table.
- [ ] Measure the small configuration against its first bounded run. Flag runs over 5 minutes or 2 GiB peak memory.

### PR03 · Run a pinned Python fixture offline in Isolate

**Milestone** 1. Moodle launch and verified execution foundations

**Depends on** PR02

Package CPython and a fixed execution profile with Nix. Test the profile directly on restricted Linux. [Execution design](execution.md)

- [ ] Reject unapproved commands, mutable profiles and missing limits. Distinguish a student program error from infrastructure failure.
- [ ] Run a correct fixture, a timeout and an output flood offline. Verify process and scratch cleanup. A missing sandbox stops execution.
- [ ] Compare an empty sandbox with the Python fixture. Record cold startup and peak memory. Flag warm p95 over 3 seconds or any host out-of-memory kill.

### PR04 · Publish an exercise and restore learner drafts

**Milestone** 2. End-to-end Python grading

**Depends on** PR01

Let an instructor bind a reviewed exercise revision to a Moodle resource link. Render the problem and editor side by side and save versioned learner drafts. [Moodle activity setup](moodle-seb.md)

- [ ] An instructor publishes a manually validated fixture. A learner opens it from Moodle, edits, reloads and recovers the draft.
- [ ] Reject unbound resources, unauthorized edits, cross-user draft reads and stale saves. Omit hidden cases from browser responses.
- [ ] Exercise keyboard editing and the plain text fallback. Compare CodeMirror with the fallback on both client classes. Fail above 3 seconds p95 to edit, 100 ms p95 key to paint or 250 KiB initial compressed editor JavaScript.

### PR05 · Issue durable receipts and recover hand-in retries

**Milestone** 2. End-to-end Python grading

**Depends on** PR02, PR04

Store the current editor buffer and its grading job atomically. Return the receipt after PostgreSQL confirms commit. Each deliberate attempt has its own request ID, independent of draft saving. [Receipt protocol](concurrency.md)

- [ ] Test exact opening and closing times, a changed client clock, matching retries, conflicting request IDs and two deliberate submissions of identical source.
- [ ] With workers stopped, hand in twice, lose a response and restart PostgreSQL. After close, recover both receipts and verify the stored bytes and one grading job per attempt. Reject a new late hand-in.
- [ ] Compare the deadline workload with the PR01 sample write. Fail above 1 second p95 or 3 seconds p99 for receipt latency, or on any missing or duplicate attempt.

### PR06 · Schedule visible runs and hidden grading

**Milestone** 2. End-to-end Python grading

**Depends on** PR03, PR05

Connect the editor to a bounded runner. Reserve capacity for hand-ins and retain each hidden result. Before publication, check the frozen cases with a reference solution and a known wrong solution. [Execution design](execution.md)

- [ ] Replay the TLA+ traces for slot reuse, stale completions and worker crashes. Visible runs never produce grades.
- [ ] Run a visible example and hand in a solution that fails a hidden case. Interrupt a worker mid-run. Recover one result, keep hidden case data private and prevent overlapping execution of the same job.
- [ ] Compare stopped, single-slot and higher-concurrency runners. Fail above 3 seconds warm Python preview p95 outside bursts, 1 second receipt p95 during bursts or on a lost eligible attempt.

### PR07 · Send each best-score improvement to Moodle

**Milestone** 2. End-to-end Python grading

**Depends on** PR06

Record the best score and its ordered delivery event in the result transaction. Send the first score and every strict improvement independently of the learner's session. [Grade delivery](moodle-seb.md) · [Linux scenarios](end-to-end.md)

- [ ] Cover initial zero, ties, lower scores, concurrent improvements, duplicate callbacks and a lost Moodle response. Reconcile ambiguous outcomes before advancing.
- [ ] Complete attempts scoring 40, 95, 95 and 0 in that order. Verify four receipts and updates of 40 then 95 while open.
- [ ] Closing without an improvement sends no extra score. A better attempt accepted before close can update the grade after close.
- [ ] Compare single sends with a burst of improvements. Fail above 10 seconds p95 for healthy Moodle acknowledgment, or on any missing improvement or grade regression.

### PR08 · Verify protected exam access on Windows and macOS SEB

**Milestone** 3. Supervised six-language UTN Delta pilot

**Depends on** PR07

Expose an empty launch page and require both approved page hashes on protected requests. Use the server clock and the same Moodle activity flow as practice. [Exam policy](moodle-seb.md) · [Native client scenarios](end-to-end.md)

- [ ] Test protected routes with either key missing, mismatched launch evidence, an ordinary browser and practice URLs. The server rejects access and ignores the browser clock for admission.
- [ ] On physical Windows and macOS devices, run the same exercise through the proxy using current stable SEB. Verify the launch, both hashes, visible runs, receipts, grade updates and closing behavior. Record versions and configurations.
- [ ] Hand in after the launch ticket expires within an active session. Recover a saved draft after session expiry and relaunch within the window.
- [ ] Compare practice and exam on both clients. Fail above 3 seconds p95 to edit or 1 second p95 to receive a receipt.

### PR09 · Validate offline grading for all six languages

**Milestone** 3. Supervised six-language UTN Delta pilot

**Depends on** PR06

Add C, C++, Haskell, Prolog and Lean 4 to the pinned Python profile. Record the exercise contract for each. [Language profiles](execution.md)

- [ ] Exercise compiler, interpreter, comparator and resource-limit verdicts with known fixtures.
- [ ] Run all six profiles offline on two hosts. Verify matching verdicts and scores and the correct language on receipts.
- [ ] Compare one slot with increasing concurrency by language. Publish peak memory and queue drain times. Fail on a host out-of-memory kill, a differing verdict or receipt p95 above 1 second.

### PR10 · Rehearse the UTN Delta pilot and publish evidence

**Milestone** 3. Supervised six-language UTN Delta pilot

**Depends on** PR08, PR09

Prepare reproducible installation, backup and recovery. Confirm licensing and university data rules before publication. [Capacity rehearsal](evaluation.md) · [Academic proposal](../catedra/01-anteproyecto.md)

- [ ] The evidence checker fails when a receipt is missing, a job appears twice or the winning grade is wrong.
- [ ] Restore to a clean host. In an authorized FRD test course, check both native SEB clients, the gradebook and lost-reply recovery. Record deployment risks in Spanish for the course.
- [ ] Compare idle and loaded results at 50, 100 and 150 learners in controlled tests. Fail a cohort for an incorrect grade, lost attempt or exceeded budget. Publish the largest passing cohort and tested hardware.

### PR11 · Deliver the browser IDE and visible test table

**Milestone** 4. Browser IDE and university distribution

**Depends on** PR10

Pair the problem and CodeMirror editor with expected and actual output for visible tests. Keep **Run visible tests** and **Hand in** separate. [Workspace design](university-release.md)

- [ ] Check language switching, draft recovery, stale results, source diagnostics, keyboard navigation and the plain text fallback. Keep hidden cases private.
- [ ] On Linux and both native SEB clients, fix a failing visible test, hand in, edit while grading and retrieve the receipt for the exact submitted source.
- [ ] Compare with the pilot editor on low-end and 2019 clients. Fail above 3 seconds p95 to edit, 100 ms p95 key to paint or 250 KiB initial compressed editor JavaScript.

### PR12 · Package the optional Moodle course block

**Milestone** 4. Browser IDE and university distribution

**Depends on** PR10

Build the `block_repldelta` PHP ZIP. List accessible REPL-Delta exercises in course order and link to Moodle's existing External tool activities. Keep execution in the Rust services. [Moodle plugin design](university-release.md)

- [ ] Test hidden and restricted activities, unrelated tools and course copies. Each learner sees only permitted exercises for the current course.
- [ ] Install the ZIP and launch both ways. Confirm the same draft, receipts and grade column. Upgrade and remove the block and verify that the original activity and grades still work.
- [ ] Compare course render time with and without the block. Flag an increase above 100 ms p95 or any outbound grader request while rendering.

### PR13 · Verify the packaged release on a second Moodle site

**Milestone** 4. Browser IDE and university distribution

**Depends on** PR11, PR12

Package the three Rust executables, source, service definitions, local assets, migrations and Nix manifests. Provide a separate bilingual PHP ZIP, compatibility matrix and installation, upgrade and recovery guides. Document optional paid support separately. [Distribution plan](university-release.md)

- [ ] Check dependencies, license notices and package contents. Exclude secrets and UTN-specific configuration. An administrator can register the new site without editing source.
- [ ] Rehearse on a clean second site with synthetic accounts. Run the Linux workflow with and without the block and repeat both entry points on Windows and macOS SEB. Verify one grade column per activity and independent site data.
- [ ] Compare the packaged release with the pilot at the same cohort and hardware limits. Fail above 1 second p95 receipt or 3 seconds p95 to edit, or on a lost attempt or grade regression.
