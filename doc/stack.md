# Technology choices for the UTN Delta pilot

**Decision.** Build REPL-Delta as a [modular Rust monolith](../ARCHITECTURE.md) backed by PostgreSQL. The project owns its LTI 1.3 implementation. The web process, runner and grade sender come from one release. Keep the optional Moodle plugin in the same repository. University hardware measurements are still pending.

## Why build a separate tool?

[CodeRunner](https://marketplace.moodle.com/plugins/qtype_coderunner) adds a programming question to Moodle Quiz and uses a separate Jobe sandbox. [Virtual Programming Lab](https://vpl.dis.ulpgc.es/pages/about.html) combines editing, execution and automatic assessment inside Moodle. Both inform the student workflow. Neither plugin is required to install REPL-Delta.

The research question is whether a separately hosted LTI tool can keep accepting verifiable hand-ins on modest hardware while graders and Moodle are busy. A university can register a standard External tool and upgrade the grader independently. The [optional course block](university-release.md) gives students a Moodle entry point for all their exercises.

## What the project owns

| Area | Implement in REPL-Delta | Reuse |
| --- | --- | --- |
| Moodle integration | Registration records, login flow, launch validation, role and activity binding, grade requests and reconciliation | Rust HTTP client, established token and signing libraries |
| Hand-ins and grading | Deadline, receipts, attempt history, comparison rules, best score and ordered delivery | PostgreSQL transactions and constraints |
| Execution | Queue policy, concurrency limits, recovery, compiler profiles and result interpretation | [Sandbox and Nix toolchains](execution.md) |
| Student workspace | Exercise layout, commands, visible feedback, drafts, receipts, exam rules and SEB checks | CodeMirror for text editing, official SEB clients |
| Course navigation | Optional PHP block with exercise links | Moodle's access checks, External tool launch and gradebook |

## Why Rust

The maintainer is more comfortable reading and reviewing Rust. The repository contains a design, so changing the language now requires no application migration. Use the same language for the web process, execution supervisor and grade sender. A single [Cargo package](https://doc.rust-lang.org/cargo/guide/project-layout.html) provides a shared library and three binary targets. Commit [Cargo.lock](https://doc.rust-lang.org/cargo/guide/cargo-toml-vs-cargo-lock.html) for the release.

| Alternative | Benefit | Why the prototype takes another path |
| --- | --- | --- |
| Go with a project-owned adapter | The prior design also supports compiled services and direct ownership of LTI. | Rust better matches the maintainer's experience. Neither implementation has been benchmarked on this workload. |
| Django with [PyLTI1p3](https://github.com/dmitry-viskov/pylti1.3) | Its login and grade-service adapters could shorten a demonstration limited to LTI. | The project would delegate LTI and operate a Python web stack alongside the compiled runner. Durable receipts, scheduling and ordered grade delivery would still require project code. |

Rust carries build and protocol maintenance costs. Validate the choice with a real signed launch and grade return after logout in PR01. Measure memory, receipt latency and queue drain under the [pilot workload](evaluation.md) before claiming a hardware advantage.

## Rust LTI adapter

Keep [LTI Core](https://www.imsglobal.org/spec/lti/v1p3/) and [Assignment and Grade Services](https://www.imsglobal.org/spec/lti-ags/v2p0) in `src/lti/`. Use manual registration and a single resource link per exercise. Leave Deep Linking, roster synchronization and dynamic registration outside the pilot.

- **Launch.** Use the registered platform's public keys. Check the issuer, audience, target, time, deployment, subject and roles. Consume the browser-bound state and nonce atomically. Pass only verified activity and learner identities to the application.
- **Grade services.** The grade sender authenticates with the tool's private key, obtains a scoped OAuth token and sends ordered improvements. Read results when authorized. Keep this path independent of any browser session.
- **Library boundary.** Start with [jsonwebtoken](https://docs.rs/jsonwebtoken/latest/jsonwebtoken/) for signature verification and signed client assertions. Select one supported cryptographic provider. Restrict algorithms and configure expected claims explicitly. Use a maintained OS randomness source and [sha2](https://docs.rs/sha2/latest/sha2/) for the required hashes. Implement no custom cryptography.
- **Outbound requests.** Use [reqwest](https://docs.rs/reqwest/latest/reqwest/) with TLS, timeouts and a restricted redirect policy. Match destinations against the registered platform. Never forward a service token to another origin.

Pin reviewed dependencies during implementation. Track the [1EdTech security framework](https://www.imsglobal.org/spec/security/v1p0/) and run the [integration checks](end-to-end.md) on dependency and Moodle upgrades.

## Monolith and process boundaries

| Component | Responsibility | Initial dependency choice |
| --- | --- | --- |
| Web | LTI launch, instructor publication, editor, drafts, exam rules and hand-ins | [Axum](https://docs.rs/axum/latest/axum/) on [Tokio](https://docs.rs/tokio/latest/tokio/), local assets and campus TLS proxy |
| PostgreSQL | Sessions, published revisions, sources, job queue, results and pending grades | [SQLx](https://docs.rs/sqlx/latest/sqlx/) with PostgreSQL, bounded pools, separate roles, logged tables, migrations and backups |
| Runner | Claims jobs, enforces capacity and compares outputs | Same release on a restricted Linux host with [Isolate and Nix closures](execution.md) |
| Grade sender | Publishes ordered improvements and reconciles uncertain outcomes | Same release, scoped credentials, database queue |

The web process can issue receipts while both background processes are down. The runner has no Moodle credentials. The web process has no sandbox privileges. Start the roles as system services. PostgreSQL can [coordinate concurrent consumers](https://www.postgresql.org/docs/current/sql-select.html) and commit work with its source. This avoids a broker, a distributed cache and a second durable write. Monitor queue age, table growth, lock waits and vacuum before adding infrastructure.

## Authoring and editing

For the pilot, let an instructor bind a Moodle activity to a reviewed exercise definition. Include the statement, allowed profiles, starter source, visible examples, hidden cases, comparator, scale and dates. Validate a reference solution and a known wrong solution before publication. Freeze a revision for each sitting. Keep real tests, submissions and credentials outside the public monorepo.

Render a usable text area in the page. Enhance it with a local, minimal [CodeMirror 6](https://codemirror.net/docs/guide/) bundle. Load only the selected language support. Missing highlighting must never block editing. The [browser IDE](university-release.md) builds on this same editor. Keep compilation on the runner and serve all assets locally.

Keep **Run visible tests** and **Hand in** separate. Save a draft with a revision check. Send the current editor snapshot directly on either action, even if autosave is behind. Display draft status, server deadline, pending confirmation, receipts, attempt history and best grade distinctly. On a shared PC, clear the learner's state at logout. Never require a repository or Git account.

## Before a public release

Choose an open-source license with the authors and check dependency and redistribution terms before publication. Keep research and academic evidence in the same repository. For real learners, agree on retention, deletion, appeal access and backups with the university. Collect only necessary identifiers. Consult [Argentina's personal data law](https://www.argentina.gob.ar/normativa/nacional/ley-25326-64790/actualizacion) and the institution's data officer. Use synthetic submissions for public demonstrations.
