# REPL-Delta

- Assign specifications, architecture and planning to GPT-6.3 Astra.
- Assign all code, including tests and build configuration, to GPT-6.2 Sol with medium reasoning.
- Follow [ROADMAP.md](ROADMAP.md). PR01 and PR02 can proceed independently. Require the PR02 TLC checks in CI before implementing the runner or hand-in path.
- Run `./ci/check` from the repository root for Rust changes.

## TLC protocol checks

After changing a TLA+ model, a TLC configuration or the harness, run the [full suite](doc/concurrency.md#run-the-bounded-checks) from the repository root. It checks receipt admission, execution and grade publication. As negative controls, the harness mutates four guards individually in temporary copies. Each mutation (deadline, cleanup, generation or best score) must produce its expected counterexample.

- **Local Linux** — Run `just tlc` with JDK 21, Python 3.11 or later and `curl`. The recipe calls `./ci/tlc`, which also works without `just`. For an offline run, use `TLA2TOOLS_JAR=/path/to/tla2tools.jar ./ci/tlc`. The harness verifies the pinned checksum either way. Set `TLC_REPORT_DIR` to change the local report directory.
- **Docker** — Run `just tlc-docker` with `just` and Docker installed. The recipe builds the `repldelta-tlc` image with Java 21, runs it as the host UID and GID, and mounts the host's `target/tlc/` for reports. Each container run needs network access to download the pinned JAR.

Inspect `summary.txt` and the per-case `tlc.log` files in the run directory printed by the harness. The default path is `target/tlc/run-*/`.

The [TLC workflow](.github/workflows/tlc.yml) runs `just tlc-docker` on pushes and pull requests. It attempts to upload `tlc-evidence` even when the suite fails. The upload fails if no evidence files exist. Confirm the hosted run passed and the artifact is available before starting the runner or hand-in path.
