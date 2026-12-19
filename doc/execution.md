# Reproducible grading of untrusted programs

Start with a single source file and standard input and output. This contract works across the six languages and keeps the expected answers outside the student's process. The first complete demonstration uses Python. A language counts as supported only after its profile passes the same acceptance tests on two hosts.

## Language profiles

| Language | Proposed locked toolchain | First exercise contract | Main question to measure |
| --- | --- | --- | --- |
| Python | CPython 3 | Run a script in isolated mode with the standard library. | Interpreter startup for small cases |
| C | GCC, C17 | Compile and link one file. Run the resulting executable. | Linker memory and header availability |
| C++ | G++, C++20 | Compile and link one file with the standard library. | Compiler peak memory on template-heavy exercises |
| Haskell | GHC with a fixed package set | Build `Main` offline without fetching packages. | Build memory and temporary disk use |
| Prolog | [SWI-Prolog](https://www.swi-prolog.org/pldoc/man?section=cmdline) | Load one file with a fixed entry point. Read a case and print the result. | Termination and deterministic answer ordering |
| Lean 4 | [Lean](https://lean-lang.org/functional_programming_in_lean/find/?domain=Verso.Genre.Manual.section&name=fp-world-passing) with its standard library | Run a program with `main` using `lean --run`. | Elaboration memory and repeated startup |

Confirm with the teaching team whether Prolog needs relational queries and Lean needs theorem exercises. Each would need its own assessment contract. For Lean proofs, fix the statement and imports independently, define the allowed axioms and verify the result with a trusted checker. [Lean's proof validation guide](https://lean-lang.org/doc/reference/latest/ValidatingProofs/) explains why successful elaboration alone can accept incomplete proofs. Keep proof grading out of the claimed coverage until adversarial fixtures pass.

## Prepare once, execute offline

1. Pin a tested Nix version, Linux system target and [Nixpkgs revision in `flake.lock`](https://nix.dev/manual/nix/stable/command-ref/new-cli/nix3-flake). Define one profile per language under `nix/`. Keep the build flags, package set and command arguments under project control. Nix labels the flake interface experimental.
2. Build in advance on a trusted machine. Export each profile's full dependency closure using [Nix copy](https://nix.dev/manual/nix/stable/command-ref/new-cli/nix3-copy). Retain prior closures for regrading. Verify the installed paths and content hashes before opening the activity. A missing dependency blocks that profile.
3. Record the profile ID, closure manifest, target, source digest, exercise and test revision, comparator, limits, locale, timezone and seed policy with every grade. Fix the CPU target. Avoid host-specific optimization or uncontrolled time and randomness in exercises.
4. Replay the same corpus offline on another supported host. Compare verdicts and scores, including expected limits. Investigate differences before approval. [Nix documents remaining sources of nondeterminism](https://reproducible.nixos.org/). Pinning cannot make processor speeds equal or arbitrary programs deterministic.

## Isolation boundary

Use a dedicated Linux runner VM or machine for real student code. A small installation can place that VM on the university's existing server if capacity tests pass. Run the supervisor from the same release as the web app. Give it only the database permissions needed for its jobs. Keep Moodle keys, database credentials, the Nix daemon and host sockets outside the sandbox. Never run student code in the Moodle process.

| Candidate | Why consider it | Cost or condition |
| --- | --- | --- |
| [Isolate](https://www.ucw.cz/isolate/isolate.1.html) with cgroup v2 | Contest-oriented execution, process limits and per-run accounting. First candidate for the pilot. | Privileged helper and shared kernel. Review default mounts and cgroup delegation on the real host. |
| [nsjail](https://github.com/google/nsjail) | Namespaces, resource limits and configurable syscall filters. | More policy work across compilers. Also shares the kernel. |
| [gVisor](https://gvisor.dev/docs/architecture_guide/security/) | Adds a userspace kernel boundary. | Verify syscall compatibility, startup and memory for every language before selection. |

The sandbox must protect compilation, linking, elaboration and execution. Treat every artifact and diagnostic as untrusted. Start a fresh box for each build and case. Pass only the required read-only toolchain paths, the source or validated artifact and one input. Keep scratch space private and disposable. Deny external networking. Limit CPU time, elapsed time, memory, process count, file size, total scratch use and output bytes. Check the entire process tree and fail closed if isolation or accounting is unavailable.

The trusted grader compares bounded output outside the box. The program sees the current input. It must never receive the expected output, other cases or grading credentials. For visible runs, return bounded diagnostics. For hidden cases, suppress case data, raw output and detailed timings. Freeze the scoring rule at publication. A proposed first rule awards equal points per passed hidden case and scales the total to the Moodle maximum.

Keep compilation errors, wrong answers and resource-limit verdicts distinct from runner failures. A broken sandbox, a missing toolchain or host memory pressure must trigger retry or staff review. Awarding zero for those faults would grade the server.

## Admission tests for each language

Run correct, incorrect, syntactically invalid, non-terminating, memory-heavy and excessive-output fixtures. Test isolation with harmless canary files and a controlled network destination. Check for leftover files and processes after timeout and forced restart. Measure cold and warm startup, peak memory, CPU and disk per phase. Approve separate limits and slot counts only after the [capacity rehearsal](evaluation.md).
