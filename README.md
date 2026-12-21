# REPL-Delta

REPL-Delta is a university project to build an open-source, self-hosted programming grader for Moodle. Students open an LTI 1.3 activity, write code, run visible tests and hand in without Git. Supervised labs use Safe Exam Browser.

The Rust prototype accepts a signed LTI 1.3 launch from Moodle in the existing browser tab. It opens one PostgreSQL-backed session even if two web processes receive the same callback. The [synthetic grade sender](doc/ags.md) can use the stored grant within that hour to send 40 then 95 after the browser closes. The launch page displays only launch status and the availability of Safe Exam Browser page hashes.

The practice workspace lets an instructor publish a reviewed Python fixture to a Moodle activity. Learners can edit and save individual drafts in CodeMirror or a plain text area. The [roadmap](ROADMAP.md) covers execution and automatic grade publication. Use synthetic data only.

## Check the prototype locally

Use rustup with the pinned Rust 1.100.1 toolchain and a disposable PostgreSQL 16 instance. The synthetic HTTPS tests also use OpenSSL development libraries and `pkg-config` on Linux. Export `DATABASE_URL` for a synthetic test database. The test role needs permission to create databases because each SQLx test uses its own migrated database. Keep those privileges separate from the web service role.

Run `./ci/check` from the repository root for formatting, shared lints, offline SQLx compilation and tests, including signed launches without Moodle. Offline compilation uses the workspace `.sqlx/` metadata. Running the tests still requires PostgreSQL. Run one suite at a time per PostgreSQL instance because concurrent runs reuse SQLx test database names.

To verify the queries against a fresh schema, install SQLx CLI 0.8.6 with PostgreSQL support. With `DATABASE_URL` pointing to the disposable database, run `sqlx migrate run --source db/migrations` followed by `cargo sqlx prepare --check --workspace -- --all-targets --all-features`. See the [SQLx workflow](doc/runner.md#postgresql-across-the-workspace) for updating metadata.

Run `./ci/tlc` on Linux with JDK 21, Python 3 and `curl` to check [receipts, execution and grade publication](doc/concurrency.md#run-the-bounded-checks). Four deliberate changes to the deadline, cleanup, generation and best-score guards must each produce a counterexample.

## Verify PR01 on Linux

Run [the Moodle test](tests/e2e/) with `python3 tests/e2e/run.py`. It creates a disposable course and checks launch navigation, browser-independent score delivery and the instructor’s gradebook. The [interop benchmark](bench/interop/) measures signed launches and durable sample writes against plain handlers.

See the [PR01 results](doc/results/pr01.md) and [physical SEB schedule](doc/end-to-end.md#pr01-native-check-schedule). The Linux test runs in Chromium. Each native client needs a separate check before PR08.

## Verify exercise publication and drafts

The Moodle test also covers the instructor’s publication, the learner’s keyboard workflow and draft recovery. Set `REPLDELTA_EDITOR_BENCHMARK=1` to collect the editor comparison. See the [test guide](tests/e2e/) and [PR04 results](doc/results/pr04.md).

## Inspect the login redirect

Point `DATABASE_URL` at the migrated database and start the server with the [sample registration](crates/repldelta-web/examples/registration.json).

```sh
cargo run --locked -p repldelta-web -- crates/repldelta-web/examples/registration.json
```

In another terminal at the repository root, use `jq` and `curl` to inspect the response without following the redirect.

```sh
sample=crates/repldelta-web/examples/registration.json
curl -iG http://127.0.0.1:8080/lti/login \
  --data-urlencode "iss=$(jq -r .issuer "$sample")" \
  --data-urlencode 'login_hint=synthetic' \
  --data-urlencode "target_link_uri=$(jq -r .target_link_uri "$sample")"
```

Expect HTTP 303. Look for the configured authorization endpoint, state and nonce in `Location`. The sample contains a synthetic public key. Its private key is absent from the repository. To post a signed launch to `/lti/launch` in a browser, use your own test platform registration and an HTTPS proxy for the secure cookie.

PostgreSQL keeps up to 1,024 pending logins across web processes. Challenges expire after five minutes and survive web restarts.

## Project documents

- [Architecture and Moodle launch flow](ARCHITECTURE.md)
- [PostgreSQL challenges and launch sessions](doc/database.md)
- [OAuth and the synthetic Moodle grade sender](doc/ags.md)
- [Roadmap and acceptance tests](ROADMAP.md)
- [Change history](CHANGELOG.md)
- [Technology choices](doc/stack.md)
- [Moodle, exam access and grade return](doc/moodle-seb.md)
- [Linux end-to-end setup and native SEB tests](doc/end-to-end.md)
- [Browser IDE, Moodle plugin and university distribution](doc/university-release.md)
- [Hand-ins, concurrency and TLA+](doc/concurrency.md)
- [Rust runner, grading and compile-time SQL checks](doc/runner.md)
- [Sandbox and language profiles](doc/execution.md)
- [Capacity rehearsal](doc/evaluation.md)
- [Avance para la cátedra](catedra/01-anteproyecto.md)
