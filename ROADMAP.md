# REPL-Delta roadmap

Build the [Rust LTI 1.3 tool](ARCHITECTURE.md) with PostgreSQL and established cryptographic libraries. By PR07 a learner can open a full-page workspace from Moodle, edit Python, run visible tests and hand in twice. Each attempt has a durable receipt. Moodle receives the first score and each improvement.

PR10 tests all six languages in the supervised UTN Delta pilot. PR11 through PR13 refine the IDE, add the optional PHP course block and verify [distribution to universities](doc/university-release.md).

## Landing order and dependencies

These identifiers describe planned changes. Start PR01 and PR02 independently from the main branch. Each later change starts after its listed prerequisites land. PR03 and PR04 can proceed in parallel, as can PR07 and PR09, then PR11 and PR12.

| ID | Requires | Outcome | Planned paths |
| --- | --- | --- | --- |
| PR01 | Main | Launch the Rust LTI 1.3 tool from Moodle | `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `ci/check`, `crates/repldelta-lti/`, `crates/repldelta-web/`, `db/`, `tests/e2e/`, `bench/interop/`, `doc/end-to-end.md` |
| PR02 | Main | Check the concurrency protocol | `spec/`, `ci/tlc`, `doc/concurrency.md` |
| PR03 | PR02 | Run an isolated Python case offline | `flake.nix`, `flake.lock`, `nix/`, `fixtures/python/` |
| PR04 | PR01 | Launch an exercise and recover edits | `crates/repldelta-web/`, `crates/repldelta-lti/`, `web/`, `db/` |
| PR05 | PR02, PR04 | Issue a durable receipt per hand-in | `crates/repldelta-web/src/attempts/`, `db/`, `web/`, `bench/admission/` |
| PR06 | PR03, PR05 | Run previews and grade every attempt | `crates/repldelta-runner/`, `crates/repldelta-web/`, `db/`, `web/` |
| PR07 | PR06 | Publish each improvement to Moodle | `crates/repldelta-grades/`, `crates/repldelta-lti/`, `db/`, `web/`, `tests/e2e/` |
| PR08 | PR07 | Enforce exam access in Windows and macOS SEB | `crates/repldelta-web/src/exam/`, `web/exam/`, `deploy/`, `tests/e2e/`, `doc/moodle-seb.md` |
| PR09 | PR06 | Validate the other five language profiles | `nix/`, `flake.lock`, `crates/repldelta-runner/src/profiles/`, `fixtures/`, `web/languages/` |
| PR10 | PR08, PR09 | Rehearse the pilot and publish evidence | `bench/`, `deploy/`, `doc/results/`, `catedra/`, `LICENSE` |
| PR11 | PR10 | Deliver the browser IDE and visible feedback | `web/editor/`, `web/languages/`, `tests/e2e/ide/` |
| PR12 | PR10 | Package the optional Moodle course block | `moodle/blocks/repldelta/`, `tests/e2e/moodle/` |
| PR13 | PR11, PR12 | Verify installation at a second site | `deploy/`, `moodle/`, `tests/e2e/`, `doc/university-release.md`, `doc/results/` |

Each change includes its tests and evidence. Update this checklist and the changelog only for verified work. Before each performance comparison, measure the current main branch first under the [same conditions](doc/evaluation.md). For a new capability, use the named control. All thresholds are provisional.

Review student, instructor and administrator interactions with the project owner before merging PR04 through PR09 and PR11 through PR13. Use synthetic accounts until the campus, recovery and isolation checks pass.

## PR01. Implement the Rust LTI 1.3 adapter

Start from main. Use maintained libraries for token verification and signing. Complete all PR01 checks before starting PR04.

- [x] Create a Cargo workspace with shared lints for the [LTI adapter](doc/stack.md) and web entry point.
- [x] Test OpenID Connect login and a signed synthetic resource link launch against a manual registration. Reject mismatched browser cookies and repeated launches.
- [x] Move [challenge storage](doc/database.md) to PostgreSQL. Race the same callback against [two web processes](crates/repldelta-web/tests/callback_race.rs) and verify that only one opens a session.
- [x] Implement [OAuth client credentials and Assignment and Grade Services (AGS) score and result requests](doc/ags.md). Verify the sender against a synthetic HTTPS platform.
- [x] Test [manual key rotation](crates/repldelta-web/tests/key_rotation.rs) and reject invalid signatures, changed targets, replayed state or nonce, unknown deployments and [unauthorized grade operations](crates/repldelta-web/tests/ags.rs).
- [x] Set up the [Linux end-to-end environment](doc/end-to-end.md) with Moodle, PostgreSQL, HTTPS and Playwright. The [test run](doc/results/pr01.md#linux-browser-scenario) verified a same-tab top-level launch with no additional login or plugin, then sent 40 and 95 to one column after the learner browser closed. The instructor verified the final grade.
- [x] Add the early checks to the [native test schedule](doc/end-to-end.md#pr01-native-check-schedule). The provisional Windows and macOS slots each await device access. PR08 requires both native results.
- [x] [Compare the launch and a durable sample write with a plain handler](doc/results/pr01.md#launch-and-durable-write-benchmark). Flag combined web and sender memory over 256 MiB or p95 write acknowledgment over 1 second at 150 clients.

## PR02. Check the protocol in TLA+

Start from main. The bounded receipt model covers only admission. Require the full [receipt, execution and publication protocols](doc/concurrency.md) to pass TLC in CI before implementing the runner or hand-in path.

- [x] Run TLC on a bounded model of receipt recovery and the admission deadline. Confirm that allowing admission at closing violates `WindowSafety`.
- [x] Model execution and grade publication. Verify all three protocols locally.
- [x] Confirm the [TLC workflow](.github/workflows/tlc.yml) passes in hosted CI and [verify the uploaded evidence](doc/results/pr02.md#hosted-evidence).
- [x] Check the invariants, progress assumptions and deadlocks. Remove the cleanup, generation and best-score guards separately. Require a counterexample for each mutation.
- [x] Run TLC on one-slot and two-slot configurations. Archive successful output and failing traces. [Replay a lost receipt, a delayed worker and out-of-order grades](doc/concurrency.md#hand-replays) by hand against the transition table.
- [x] [Time the small CI configuration](doc/results/pr02.md) against its first bounded run. Flag over 5 minutes or 2 GiB peak memory. Split configurations if needed and retain every safety property.

## PR03. Isolate Python

- [ ] After PR02, package CPython and a fixed runner profile in the PR03 paths. Prepare the [sandbox](doc/execution.md) on a restricted Linux host. Test the profile directly with fixtures so this change can run independently of PR01.
- [ ] Unit tests reject unapproved commands, mutable profiles and missing limits. Distinguish student errors from infrastructure failures.
- [ ] Run a correct program, a timeout and an output flood offline. Verify the scratch directory and process tree are empty afterward. A missing sandbox must stop execution.
- [ ] Compare an empty sandbox with a trivial Python case. Flag warm p95 over 3 seconds or any host out-of-memory kill. Record cold startup and peak memory.

## PR04. Open and edit an exercise

- [x] After PR01, connect the Rust adapter to exercise publication and versioned drafts. An instructor binds a manually validated fixture to one Moodle resource link. A learner opens the same activity and sees the problem beside the editor. PR06 adds automated validation.
- [x] Test rejection of unbound activities, unauthorized edits, cross-user draft reads and stale saves.
- [x] Verify instructor publication, keyboard editing, draft recovery, the plain text fallback and hidden case privacy in the [Moodle browser run](doc/results/pr04.md#moodle-interoperability).
- [x] [Compare CodeMirror with the plain text area](doc/results/pr04.md#editor-benchmark) on both modeled client classes. Both passed 3 seconds p95 to edit, 100 ms p95 key to paint and 250 KiB initial compressed editor code. The project owner accepted these profiles for PR04. Physical client measurements remain pending.

## PR05. Accept and recover every hand-in

- [ ] After PR02 and PR04, implement the admission transaction and receipt history in the PR05 paths. Hand in the current buffer independently of draft saving.
- [ ] Test exact opening and closing times, an altered client clock, matching retries, conflicting request IDs and two deliberate submissions of identical source.
- [ ] Stop all workers. Submit twice, lose a response, restart PostgreSQL and recover both receipts after closing. Match stored bytes and one grading job per attempt. Refuse a new late hand-in.
- [ ] Compare the PR01 sample write with the deadline workload. Fail above 1 second p95 or 3 seconds p99 for receipts, or on any missing or duplicate attempt.

## PR06. Schedule visible runs and hidden grading

- [ ] After PR03 and PR05, connect the [PostgreSQL queue and Tokio supervisor](doc/runner.md) to the editor. Bound visible work, reserve admission capacity and retain every hidden result. Before opening an exercise, run the reference and known wrong solutions against its frozen cases.
- [ ] Replay PR02 traces for slot reuse, stale completions and worker crashes. Verify that previews cannot create grades.
- [ ] Run a visible example, then submit a program that fails a hidden case. Kill a worker mid-run. Recover one result, no leaked case data and no overlapping execution.
- [ ] Compare stopped, single-slot and higher-concurrency runners. Fail above 3 seconds warm Python preview p95 outside bursts or 1 second receipt p95 during bursts. Fail on any lost eligible attempt.

## PR07. Update the best grade

- [ ] After PR06, commit the best score and ordered delivery events with each result in the PR07 paths. Send grades independently of the browser session.
- [ ] Test an initial zero, ties, lower scores, two concurrent improvements, duplicate callbacks and an ambiguous send. Require a strict increase after the first score.
- [ ] Automate the [Linux practice workflow](doc/end-to-end.md) through Moodle. Complete attempts in score order 40, 95, 95, 0. Observe four receipts and only 40 then 95 in Moodle while open. Drop a response and reconcile. Close without improvement and confirm no extra score. In a separate run, finish a better attempt after close and confirm the grade changes.
- [ ] Compare a single send with a burst of improvements. Fail above 10 seconds p95 for healthy Moodle acknowledgment, any lost improvement or a grade regression.

## PR08. Enforce the exam gate

- [ ] After PR07, apply the [SEB policy](doc/moodle-seb.md) in the PR08 paths. Keep only authentication and the empty launch page public to browsers.
- [ ] Test every protected route with each key missing, with another session's page hashes and via practice URLs. Verify the server window survives client clock changes. Hand in after launch ticket expiry. Relaunch after session expiry and recover the saved draft.
- [ ] Run the [native client scenario](doc/end-to-end.md) through the proxy on a physical Windows PC with the latest stable Windows SEB. Verify the empty launch page, both page hashes, visible tests, receipts, grade updates and deadline. Reject an unapproved configuration.
- [ ] Repeat on a physical Mac with the latest stable macOS SEB. Verify page-bound hashes through the JavaScript API. On both platforms, an ordinary browser must receive no protected exam content or actions.
- [ ] Compare practice and exam mode on each client. Fail above 3 seconds p95 to edit or 1 second p95 to receive a receipt. Record the tested builds and settings.

## PR09. Validate all language profiles

- [ ] After PR06, add C, C++, Haskell, Prolog and Lean 4 in the PR09 paths. Record the exercise contract for each.
- [ ] Test compiler, interpreter, comparator and limit verdicts with known fixtures for each profile.
- [ ] Replay the six profiles offline on two hosts. Require matching verdicts and scores. Check the correct language is shown on every receipt.
- [ ] Compare one slot with increasing concurrency per language. Fail on any host memory kill, differing verdict or receipt p95 above 1 second. Publish per-language memory and drain times.

## PR10. Rehearse at UTN Delta and document the result

- [ ] After PR08 and PR09, prepare a reproducible installation, backup and recovery procedure in the PR10 paths. Confirm licensing and the university's data rules before publishing.
- [ ] Test the evidence checker against a missing receipt, duplicate job and wrong winning grade. Each defect must fail the check.
- [ ] Restore on a clean host. Rehearse the full path in an authorized FRD test course on both SEB clients. Verify gradebook values and a lost-reply recovery. Record remaining deployment risks in Spanish for the course.
- [ ] Run the [50, 100 and 150 learner matrix](doc/evaluation.md) on controlled infrastructure. Compare idle and loaded results. Fail a cohort for any incorrect grade, lost attempt or breached budget. Report the largest verified class and its hardware.

## PR11. Deliver a modern browser IDE

- [ ] After PR10, extend the pilot editor in the PR11 paths. Pair the statement and CodeMirror workspace with a [CodeRunner-style visible test table](doc/university-release.md). Keep **Run visible tests** and **Hand in** separate.
- [ ] Test language switching, saved drafts, stale results after edits, source diagnostics, keyboard navigation and the plain text fallback. Hidden case details must never reach the browser.
- [ ] On Linux and both native SEB clients, fix a failing example using expected and actual output. Hand in, edit again while grading and reopen the receipt. Confirm the stored source matches the submitted revision.
- [ ] Compare with the pilot editor on the low-end and 2019 clients. Fail above 3 seconds p95 to edit, 100 ms p95 key to paint or 250 KiB of initial compressed editor JavaScript.

## PR12. Package the Moodle course block

- [ ] After PR10, build the optional PHP plugin `block_repldelta` in the PR12 paths. List available exercises in course order. Link to Moodle's External tool activities. Keep all grading and process management outside PHP.
- [ ] Test permissions, hidden and restricted activities, unrelated tools and course copies. A learner must see only accessible exercises from the current course.
- [ ] Install the ZIP on test Moodle. Launch via both the activity and the block. Confirm the same draft, attempts and grade column. Upgrade and remove the block. Verify the original activity and grades remain usable.
- [ ] Compare the same course with and without the block. Flag over 100 ms additional p95 page time or any outbound grader request during course rendering.

## PR13. Verify distribution to other universities

- [ ] After PR11 and PR12, package the [self-hosted release](doc/university-release.md) with three Rust executables, service definitions, editor assets, migrations, toolchain manifests, source and a separate optional PHP ZIP. Include a compatibility matrix, bilingual plugin strings and installation, upgrade and recovery guides. Describe optional paid deployment and support separately.
- [ ] Check the packages for missing dependencies, licenses, secrets and UTN-specific configuration. Verify a new administrator can configure a separate registration without editing source.
- [ ] Rehearse installation on a clean second site with synthetic accounts. Run the Linux suite with and without the block. Repeat both entry points in Windows and macOS SEB. Confirm one grade column per activity and no data shared with the pilot.
- [ ] Compare the packaged release with the pilot at the same tested cohort and hardware limits. Fail above 1 second p95 receipt time, 3 seconds p95 to edit or any lost attempt or grade regression.
