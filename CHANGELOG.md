# Changelog

## Unreleased

### Added

- A Moodle practice workspace with an instructor publication flow, a Python editor, and versioned learner drafts. The plain text fallback saves through a native HTML form when JavaScript is unavailable.

- Rust workspace with shared lints, an LTI library and a loopback web server. The server accepts a signed synthetic resource link launch once per browser-bound challenge.
- PostgreSQL-backed challenges and one-hour launch sessions. A two-process test verifies that only one callback opens a session. Additional checks cover rollback, expiry while waiting for a lock and SQLx query metadata.
- [OAuth client credentials and AGS grade requests](doc/ags.md) for a single authorized learner and line item. Synthetic HTTPS tests exercise score delivery and result lookup. A separate test covers manual platform signing key rotation.
- An empty launch page that reports Safe Exam Browser page hash availability locally, with separate provisional [Windows and macOS test slots](doc/end-to-end.md#pr01-native-check-schedule).
- A [Linux benchmark](bench/interop/) for signed launches and committed sample writes, with [evidence at up to 150 concurrent clients](doc/results/pr01.md#launch-and-durable-write-benchmark).
- A reproducible [Moodle and Playwright test](tests/e2e/) that verifies the same-tab launch and instructor-visible grade delivery after the learner browser closes.
- Bounded TLA+ models for receipt recovery, one-slot and two-slot execution, and ordered grade publication. `./ci/tlc` checks safety, progress and deadlocks and requires four guard-specific counterexamples. The [local results](doc/results/pr02.md) include the receipt baseline.
- Initial prototype plan and acceptance criteria for the UTN Delta pilot.
- Research notes on the stack, Moodle, Safe Exam Browser, submission reliability, sandboxing and capacity testing.
- First Spanish project proposal for the university course.
- Linux end-to-end test plan and physical Windows and macOS SEB acceptance checks.
- Design for the browser IDE, optional Moodle course block and university release.
- Architecture guide covering what a university installs, the student workflow and process boundaries.

### Changed

- Selected Rust in place of the earlier Go proposal for the project-owned LTI 1.3 adapter, web service, runner and grade sender. The adapter still uses established cryptographic libraries.
- Selected a full-page Moodle External tool launch in the existing window for assignments and supervised exams. The optional PHP block links to that activity.
