# Capacity rehearsal for 50 to 150 students

The class size comes from the project brief. Server CPU, RAM, storage, network and installed Moodle version are unknown. Every limit below is a proposed acceptance target. None is a benchmark result or a minimum hardware claim.

## Equipment and baselines

Record the host and VM CPU limits, memory, disk type, free space, filesystem, PostgreSQL durability settings, Moodle release, proxy, clock offset and network latency. Record the tested OS, SEB build, browser engine, available RAM and CPU on a low-end student machine and a 2019 lab computer.

If lab access is pending, start with a Linux VM capped at 2 vCPUs and 4 GiB total for the grader, database and runner. Repeat with 4 vCPUs and 8 GiB. These are stress profiles chosen to find the point of saturation. Record the cost of any separate runner VM. Keep Moodle and the load generator on separate hosts and measure their load too. Use a controlled test Moodle for bursts. Reserve campus testing for an authorized test course.

Before each change, run the same probe on the current main branch. If a capability is new, record its absence and use the comparison in the roadmap. Preserve the commit, lock files, configuration, fixtures and raw measurements. Never report a percentage improvement over an absent baseline.

## Workload

1. Use synthetic, distinct learner accounts. Start 50, then 100, then 150 sessions. Open the same exercise over one minute. Include the complete sign-in and editor load in a separate browser run.
2. For each learner, edit a 10 KiB file, save a draft, run two visible tests and make two deliberate hand-ins. Submit the second attempt in the last ten seconds. At 150 learners this produces 300 attempts and a final burst averaging 15 new attempts per second. Also send one synchronized burst to expose connection limits.
3. Repeat with the runner stopped, then with one slot, then with more slots while resources permit. Compare one language at a time and a mixed class. Include a compile-heavy class and a slow or offline Moodle grade endpoint. Record each workload separately.
4. In a separate recovery run, drop the reply for every tenth committed attempt. Retry after close with the same request ID. Kill a worker during compilation and another after grading. Restart PostgreSQL with intact storage. Check the accepted source digests, jobs, best scores and gradebook against the fixture manifest.

Follow the [Linux and native SEB test plan](end-to-end.md) for functional checks. Report HTTP load results separately from native SEB compatibility. Repeat the editor measurements with the full IDE and with the plain text fallback. For the optional Moodle block, compare course pages with the block enabled and disabled on the same site.

## Proposed pass criteria

| Probe | Failure threshold | Reason |
| --- | --- | --- |
| Hand-in, click to durable receipt on the lab network | p95 over 1 second or p99 over 3 seconds | Leave time to resolve an uncertain response before closing. |
| Correctness at deadline | Any lost eligible attempt, false receipt, duplicate work record, late new admission or lower published best | Latency numbers alone can hide dropped requests. |
| Editor on both client classes | Cold launch to editable page p95 over 3 seconds, key to paint p95 over 100 ms or initial compressed editor JavaScript over 250 KiB | Keep typing responsive without loading every language. |
| Web process and grade sender combined | Peak proportional memory over 256 MiB under the pilot workload | Preserve most of the small VM for PostgreSQL, the OS and compilers. Record the runner separately. |
| Visible feedback | Warm Python example p95 over 3 seconds outside the deadline burst | Interactive feedback should fit between edits. Report other languages separately. |
| Grade sender with healthy Moodle | p95 over 10 seconds from committed improvement to acknowledged score, or any missing improvement after drain | Test the full ordered path, including closely spaced scores. |
| Sandbox and recovery | Any host out-of-memory kill, leftover process, cross-attempt data, orphaned receipt or infrastructure error scored as zero | Preserve the ability to accept work during grading. |

Report cold and warm queue wait, execution time and drain time by language. Do not set a final drain deadline until the teaching team reviews measured results. If a host fails at 150, publish its largest passing cohort and the limiting resource. Keep durability and isolation unchanged.

## Measurement and decisions

Start with one slot. Subtract peak web, sender, PostgreSQL, supervisor, OS and a safety reserve from available RAM. Admit a combination of jobs only when their enforced memory limits fit the remainder. Raise concurrency only if CPU, disk and receipt measurements still pass. Limit or defer visible runs first under pressure.

Alternate baseline and candidate at least five times each under matched conditions. Record the median and range of per-run percentiles, failures, timeouts, refusals, queue depth, CPU, memory peak, disk latency, WAL flush and database wait times. Profile a separate run to identify the limit. If the generator saturates or run-to-run noise exceeds the difference, mark the comparison inconclusive.

Count every expected request and verify its effect. Report censored timeouts separately. Compare measured end-to-end times with storage and execution costs. Archive the command, anonymized evidence and pass or fail decision for each class size in `doc/results/` when measurements exist.
