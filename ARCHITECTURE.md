# REPL-Delta architecture

**Design for the prototype.** A student selects **Sum two integers** on a Moodle course page. The same browser tab opens a full-page coding workspace with the problem on the left, the editor on the right and test feedback below. Moodle identifies the student. REPL-Delta saves the code, runs it and returns the best score to one Moodle gradebook column.

The university runs three Rust executables from one release. Moodle launches the workspace over HTTPS through its built-in External tool activity. An optional PHP plugin lists the course's exercises. The IDE and grader work without that plugin.

## Why a full-page Moodle activity

The useful part of [CodeRunner](https://marketplace.moodle.com/plugins/qtype_coderunner) for this project is the quick cycle of editing, checking examples and correcting a solution. The [workspace design](doc/university-release.md) gives students that feedback while keeping **Run visible tests** separate from **Hand in**.

| Moodle entry point | Consequence | Decision |
| --- | --- | --- |
| [External tool, Existing window](https://docs.moodle.org/502/en/LTI_External_tools) | The IDE gets the whole tab. It can use a first-party session and open inside the same SEB window. Moodle keeps the activity and gradebook. | Use for both assignments and exams. |
| Embedded External tool | Course navigation stays visible. The frame reduces editor space and requires additional testing of focus, sizing and cross-site cookies. | Revisit if a course needs persistent Moodle navigation. |
| [Native Quiz question type](https://moodledev.io/docs/5.1/apis/plugintypes/qtype) | A teacher can mix code with other questions. The question engine expects Moodle attempt state, response restoration and grading semantics. | A separate integration if mixed quizzes become a requirement. |

The first release supports one exercise per activity. A programming exam uses the same activity in supervised mode. It does not appear as a question inside Moodle Quiz. The server owns the hand-in deadline and attempt history in both modes.

## What the university installs

| Location | Artifact | Responsibility |
| --- | --- | --- |
| Moodle | Built-in `mod_lti` and one registered tool | Course access, signed launch and gradebook. |
| Moodle, optional | `block_repldelta` PHP ZIP | Course index of permitted activities. Each link opens Moodle's existing activity URL. |
| Application host | `repldelta-web` and local browser assets | LTI login, instructor setup, editor, exam checks, drafts and receipts. |
| Application host | `repldelta-grades` | Ordered grade delivery, reconciliation and retries after logout. |
| Restricted Linux VM or host | `repldelta-runner`, Isolate and pinned Nix closures | Bounded compilation, execution and result comparison. |
| PostgreSQL | REPL-Delta database and migrations | Durable attempts, jobs, results and pending grade updates. Moodle keeps its own database. |

Install the Linux executables as long-running services under separate accounts. The web and grade processes can share a machine. The runner can use a dedicated VM on that machine if the [capacity rehearsal](doc/evaluation.md) passes. Only the runner needs sandbox privileges. Only the grade sender needs the private key for Moodle service requests in the pilot.

PHP never starts a binary per click or receives source code. Student programs run on the runner. Installing the ZIP alone therefore cannot provide grading. A campus administrator can upgrade or remove the block without interrupting submissions or changing grades.

## From a course click to a grade

```mermaid
flowchart LR
    M["Moodle course and gradebook"] -->|"LTI launch via browser"| W["Rust web process"]
    W -->|"Full-page IDE"| B["Browser or SEB"]
    B -->|"Run or hand in"| W
    W -->|"Store source and job"| D[("PostgreSQL")]
    D -->|"Commit confirmed"| W
    D -->|"Claim job"| R["Rust runner"]
    R -->|"Compile and run"| S["Fresh sandbox"]
    S -->|"Bounded output"| R
    R -->|"Result and any improvement"| D
    D -->|"Next grade update"| G["Rust grade sender"]
    G -->|"LTI grade services"| M
```

1. **Register once.** The administrator deploys the release, sets a public HTTPS origin and exchanges [LTI 1.3 registration details](doc/moodle-seb.md) with Moodle. Enable grade acceptance, select **Existing window** and show REPL-Delta in the [activity chooser](https://docs.moodle.org/503/en/LTI_External_tool_activity).
2. **Publish an exercise.** The instructor adds an activity, opens it as an instructor and chooses a reviewed exercise revision, language profiles, grade scale, mode and window. Bind the signed resource link to that configuration and one grade column. An unbound link shows setup only to authorized instructors. A copied course needs a new binding.
3. **Launch as a learner.** Moodle initiates OpenID Connect and returns a signed LTI resource link launch. The web process validates it and opens a session scoped to that learner and activity. Practice opens the IDE directly. Exams first show an empty page that obtains SEB evidence.
4. **Run visible tests.** Submit the current buffer to the preview queue. The editor polls for bounded diagnostics and a table of input, expected output, actual output and verdict. Previews cannot update the gradebook.
5. **Hand in.** Give each deliberate attempt its own request ID. Commit the source, frozen revision, runtime profile and grading job together. Only then display the receipt. The learner can keep editing while hidden grading runs.
6. **Publish improvements.** The runner records the result and queues a grade update in the same transaction if this is the first score or a new best. The sender posts updates in order using [Assignment and Grade Services](https://www.imsglobal.org/spec/lti-ags/v2p0). The student's browser can already be closed.
7. **Return to Moodle.** Offer a course link on the registered Moodle origin when the exam policy permits it. Reopening the activity starts a fresh launch and restores the same learner's saved work. A student can leave after receiving a receipt without waiting for the grade.

For example, four completed attempts scoring 40, 95, 95 and 0 produce four receipts and two grade updates. The gradebook ends at 95. A timed-out reply to an already stored hand-in recovers the original receipt, even after closing.

## Trust and failure boundaries

- **Identity.** Scope each activity to the verified issuer, client, deployment and resource link. Add the subject for learner data. Never accept a grade destination, learner identity or exam mode from editor fields.
- **Exams.** On every protected request verify both SEB page hashes, the launch session, activity and allowed operation. Enforce the [database clock and closing rule](doc/concurrency.md). After close, keep receipt recovery available. Continue grading earlier attempts.
- **Execution.** Keep Moodle credentials, database credentials, expected outputs and other test cases outside the [sandbox](doc/execution.md). A lease expiry triggers cleanup. Confirm the old processes have stopped before reuse. Reject stale completions.
- **Outages.** If the runner or grade sender stops, the web process can still accept attempts. If the database cannot confirm a commit, withhold the receipt and resolve the request ID. If Moodle's grade response is lost, reconcile before advancing that learner's queue. Never turn an infrastructure failure into a zero.

## Code and verification

The [Cargo workspace](https://doc.rust-lang.org/cargo/reference/workspaces.html) starts with two packages. The `repldelta-web` executable owns the HTTP routes, browser cookies and challenge store. It calls the `repldelta-lti` library to build the login redirect and verify the signed resource link. The library can test protocol rules without a web server.

The local prototype uses synthetic launches. Web processes share [PostgreSQL challenges and sessions](doc/database.md). When two processes receive the same valid callback, exactly one can consume the challenge and create a session. Both changes commit together.

PR06 adds `repldelta-runner` and PR07 adds `repldelta-grades` under `crates/`. The [runner design](doc/runner.md) assigns one Tokio task to each execution slot. PostgreSQL holds the durable queue. The grade sender reuses `repldelta-lti` without linking the web server. Keep the editor in `web/`, the PHP block in `moodle/blocks/repldelta/` and the concurrency model in `spec/`.

Rust is the maintainer's preferred language. The [stack decision](doc/stack.md) covers the alternatives and cryptographic libraries. The first [roadmap](ROADMAP.md) checks are a signed Moodle launch with grade return after logout and a TLA+ model of concurrent submissions and execution. Require both before combining the workflow. Repeat the [end-to-end scenarios](doc/end-to-end.md) on Linux and physical Windows and macOS SEB clients before claiming compatibility.
