# Test Moodle and Safe Exam Browser end to end

This is the acceptance plan for [PR01 through PR13](../ROADMAP.md). The [Rust checks](../README.md) exercise the adapter with synthetic requests. Run the Linux browser scenario and the [physical client checks](#pr01-native-check-schedule) separately.

Keep Linux as the development host. Use a regular browser for automated Moodle tests. Arrange access to a physical Windows PC and a Mac for the SEB checks. Both devices connect to the same Linux server.

| Stage | Where to run it | What a pass establishes |
| --- | --- | --- |
| PR01 | Linux with test Moodle | The Rust adapter launches in the same tab. After the learner browser closes, the instructor can see the updated grade. Schedule the two native checks and record each pending result. |
| PR04 through PR07 | Linux with a browser and isolated runner | The practice workflow preserves source, receipts and grade order through crashes. |
| PR08 and PR10 | Windows and macOS against test Moodle, then an authorized UTN Delta course | Each native client can use the protected workflow through the actual proxy. |
| PR11 through PR13 | Repeat the Linux suite and both native client runs | The IDE and optional course block preserve the same activity, exam rules and gradebook item. |

## Prepare the Linux environment

For the automated PR01 check, follow [tests/e2e](../tests/e2e/). It starts two loopback HTTPS origins and disposable containers. For a lab installation reachable from other machines, use the following setup.

1. Pin a Moodle release and the [Moodle Docker test environment](https://github.com/moodlehq/moodle-docker/tree/f0583ec8b00ebdefef51c99f15cd37e19299a998). Set `MOODLE_DOCKER_WWWROOT` to the Moodle checkout and `MOODLE_DOCKER_DB=pgsql`. For the PR01 versions, use Moodle 4.5.8, `MOODLE_DOCKER_PHP_VERSION=8.3` and `MOODLE_DOCKER_DB_VERSION=16-alpine`. The automated check pins the PHP and PostgreSQL images directly and uses Playwright. Repeat against the campus release once known.
2. Start Moodle and PostgreSQL. Give Moodle and REPL-Delta separate databases and roles. Run `repldelta-web` on Linux. Use the [synthetic score sender](ags.md#run-the-synthetic-sender) in PR01 and `repldelta-grades` from PR07. For execution tests, run `repldelta-runner` on a [restricted Linux host](execution.md) with prebuilt toolchains. Keep sandbox privileges out of the web containers.
3. Give the HTTPS proxy two names such as `moodle.test` and `grader.test`. Resolve them to the Linux host on the lab network. Set Moodle's public URL to `https://moodle.test`. Register the exact login, launch and public key URLs under `https://grader.test`. Trust the test certificate authority on the hosts, service containers, browsers and SEB devices. A remote device's `localhost` refers to itself.
4. Check that both clients reach both sites, Moodle can retrieve the tool's public keys and the grader can reach Moodle's keys, token and grade endpoints. Verify local DNS, certificate chains and Moodle's outbound request policy. Keep production network restrictions intact.
5. Create a disposable course, an instructor, two learners and one [LTI 1.3 External tool activity](moodle-seb.md). Enable grade acceptance with a maximum of 100. Grant score access. Test with and without permission to read results. Use a separate exam activity for the access checks.
6. Store synthetic exercises and expected results in `tests/e2e/`. Reset the test course and grader data between scenarios. Keep credentials and private keys out of fixtures and traces.

## Automate the Linux workflow

Use [Playwright](https://playwright.dev/docs/browsers) with separate learner and instructor browser contexts. Start from the Moodle course page. Inspect the actual gradebook as the instructor. Use a test proxy to record delivery order and deliberately drop selected responses. Record identifiers and status codes without tokens, source or hidden tests.

| Scenario | Required observation |
| --- | --- |
| Full-page launch | Start without the PHP block. The instructor binds a new activity. A learner opens it in the same tab without another login. Check that the editor is in the top-level document on the registered tool origin. |
| Access and replay | Reject a reused launch and a wrong deployment. A second learner cannot read the first learner's draft or receipts. A copied course cannot expose the original submissions. |
| Visible run | Edit, save, reload and run a wrong example. Display expected and actual output. The gradebook stays empty. |
| Durable hand-in | Stop the runner. Hand in, drop the response after commit and retry the same request. Recover one receipt and one job. A second deliberate hand-in creates a second attempt. |
| Best score | Control completion order to produce 40, 95, 95 and 0. Observe 40 then 95 while the window is open. Keep four attempts. No tie or lower score generates a new publication. |
| Browser and worker failure | Close the learner browser after receiving a receipt. Restart a worker during grading. Confirm one accepted result and the correct grade in Moodle. |
| PHP block lifecycle | Install the block and open the same activity through it. Confirm the original draft, receipts and grade column. Remove the block and repeat from the course page. |
| Lost grade response | Drop Moodle's reply after acceptance. Verify reconciliation before the next improvement. Without result access, expect a visible review state. |
| Closing time | Submit before close, finish grading afterward and recover the receipt. Reject a new hand-in exactly at closing. Use a controlled clock for the exact boundary and a short real window for the browser run. |

In an ordinary browser the exam launch must reveal only the empty page. Test the server's SEB validation separately with test fixtures. Keep test keys isolated from production. A simulated response or Playwright WebKit run cannot certify SEB.

## PR01 native check schedule

Reserve 45 minutes per device in the project plan. The windows below are provisional, in Buenos Aires time (UTC−03:00). No hardware is booked. If a device is unavailable, run its check at the first lab session with access to that platform. Record each result separately before PR08.

| Physical client | Target window | Native result |
| --- | --- | --- |
| Windows PC | 2026-12-22, 15:00–15:45 | Untested, awaiting PC access |
| Mac running macOS | 2026-12-22, 16:00–16:45 | Untested, awaiting Mac access |

Before each slot, prepare a disposable Moodle activity with **Existing window** and a synthetic learner. Use two HTTPS names the device can resolve and trust on the lab network. Keep the Rust listener on loopback behind the proxy. A URL pointing at the client’s own loopback interface cannot reach the Linux host.

First use an ordinary browser. After a successful launch the empty [diagnostic page](../crates/repldelta-web/src/launch.html) should say **LTI launch accepted.** and **Safe Exam Browser page hashes unavailable.** Then repeat under SEB. For macOS select **Prefer Modern** for the [SEB JavaScript API](https://safeexambrowser.org/developer/seb-config-key.html). Expect **Safe Exam Browser page hashes available.** only when both page values are present and well formed. The page checks their format locally. It grants no exam access. Record the result and any failure for each client independently, without copying either value.

Run `node --test crates/repldelta-web/tests/launch_probe.test.mjs` to exercise the page with a simulated bridge. These tests cover missing, malformed, immediately available and asynchronously supplied values. Only a physical launch counts as a native result.

## Check each native SEB client

Install the [latest stable SEB releases](https://www.safeexambrowser.org/download_en.html) on both physical devices. Record each OS, build, approved configuration identifier and test date. Repeat after changing the client, proxy or exam settings. SEB can restrict virtual machines under its [Windows](https://safeexambrowser.org/windows/win_usermanual_en.html) and [macOS](https://safeexambrowser.org/macosx/mac_usermanual_en.html) policies.

1. Open the approved configuration, sign in to Moodle and launch the activity. In PR01 verify that the empty page can obtain both [SEB page hashes](https://safeexambrowser.org/developer/seb-config-key.html) on each client. Record success or failure without saving the hashes.
2. From PR08, verify the [exam gate](moodle-seb.md) on every protected route. Run a visible test, hand in twice, recover the receipts and check the improved grade from a separate instructor session. Verify that exam restrictions still allow keyboard editing and required navigation.
3. Try an unapproved configuration and a normal browser. Both must fail before revealing content. In controlled request tests, omit each key in turn and use a stale page binding. Deny every protected read and write. Confirm client clock changes cannot extend the window.
4. Relaunch after session expiry and recover the last saved draft while open. Repeat the deadline test. Once the block exists, repeat through its course link and verify the same attempts and grade column.

## Record the result

Save one result per environment with the release, versions, scenario, expected and observed behavior, redacted evidence and any failure. Mark an unavailable client as untested. Keep the [50 to 150 learner workload](evaluation.md) on controlled infrastructure. Rehearse with synthetic accounts in an authorized FRD course only after the local checks pass.
