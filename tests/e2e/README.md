# Moodle interoperability on Linux

From the repository root, run:

```sh
python3 tests/e2e/run.py
```

Use a local Linux Docker Engine with host networking, Python 3.12 or later, Node.js 20 or later, npm, OpenSSL, `certutil` (from `libnss3-tools` on Debian), Chromium's Linux runtime libraries and the repository's Rust toolchain. The first run downloads the pinned Moodle sources, official Moodle PHP and PostgreSQL images, npm dependencies and Playwright Chromium. Set `REPLDELTA_MOODLE_ARCHIVE` to a local copy of the matching Moodle archive to skip its download. The harness verifies the archive SHA-256 in either case.

The harness creates a synthetic site using Moodle core APIs, starts an isolated PostgreSQL container with separate roles and databases, and launches through the course page in Chromium. Both HTTPS origins bind to loopback. TLS uses a per-run CA trusted in the private browser profile, the disposable Moodle container and the sender process. The harness removes its containers and private temporary directory when it exits.

Stock Moodle 4.5.8 grants result-read and score permissions together when grade synchronization is enabled. The first learner uses that grant as issued. For the second, the harness first checks the actual saved grant and then narrows it locally to score-only. The sender must reject a result read before any AGS call and still send both scores without requesting read access. Moodle must also reject a direct result read made with an actual score-only token. The instructor's grader report must display 95 for both learners in one activity column and Moodle's grade history must record 40 then 95 for both.

The browser verifies the empty launch page reports SEB hashes unavailable in ordinary Chromium. Physical Windows and macOS SEB checks use a separate lab setup.

## Exercise publication and draft recovery

The same command checks the exercise workflow after the gradebook assertions. The disposable database migration installs the operator-reviewed synthetic revision. Moodle's instructor launch offers that revision for publication to the current activity. Reader edits with CodeMirror, saves by keyboard, reloads and opens the activity again to recover the draft. Writer launches the same activity and saves independently with JavaScript disabled. The harness prints a report directory containing screenshots from the instructor and learner workflows.

To also compare CodeMirror with the plain text area, set `REPLDELTA_EDITOR_BENCHMARK=1`. The harness saves a 10 KiB draft through the editor and alternates 20 cold editor launches per mode on each modeled client profile. Both modes start with the same saved draft. The stopwatch starts at the Moodle activity click in an already authenticated course page. The key latency uses the second animation frame after the keydown event as a paint opportunity. The report captures raw launch and key timings, encoded JavaScript body bytes, and total JavaScript transfer bytes.

The modeled profiles use Chromium network and CPU throttling on the test host. They do not measure physical lab computers or SEB.

If the Linux host cannot create Docker bridge interfaces, set `REPLDELTA_DB_HOST_NETWORK=1`. The disposable PostgreSQL container then listens on a free loopback port via host networking, and the harness still removes its state at exit.

### Review the operator setup

In the disposable run, `tests/e2e/seed.php` uses Moodle core APIs to create the External tool activity, enroll the synthetic instructor and learners, and register the launch endpoint. `tests/e2e/run.py` writes the tool-side registration scoped to that Moodle issuer, client ID and deployment, with the Instructor and Learner role URIs allowlisted. The migration `db/migrations/0003_exercise_drafts.sql` installs the reviewed Python fixture. To reproduce the review, verify the fixture title, statement, starter source and public example in the migration and run the integration command above. In the instructor screenshots, the activity starts ready to publish and then shows its published state. The learner screenshots show the same statement and public example alongside the saved draft.
