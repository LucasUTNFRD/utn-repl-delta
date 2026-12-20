# Moodle launch, exam access and grade return

Moodle owns enrolment and the gradebook. The [project's Rust adapter](stack.md) handles LTI 1.3 login, launch and grade services. The [optional Moodle block](university-release.md) links to the same activities. Every entry point uses one launch and exam policy. The [end-to-end test plan](end-to-end.md) covers both paths.

## One activity per exercise

For the pilot, register the tool manually over HTTPS. Configure the login initiation URL, allowed launch redirect, tool public key set and the Moodle authorization, token and public key endpoints. Select **Existing window** for a [full-page launch](../ARCHITECTURE.md). Verify that the tool becomes the top-level page in the same tab. This keeps the editor out of a nested frame and avoids relying on third-party cookies.

Enable grade acceptance and the Assignment and Grade Services (AGS) score permission. Require a single line item and a known maximum grade. On an authorized instructor's first launch, show setup for the unbound resource link. Let the instructor select and publish a frozen exercise revision, allowed languages, mode and window. Learners see no content until publication. A copied course needs a new binding. This keeps Deep Linking, roster synchronization and automatic grade column creation outside the pilot.

[Moodle documents launch containers and grade acceptance](https://docs.moodle.org/502/en/LTI_External_tools). [LTI Core](https://www.imsglobal.org/spec/lti/v1p3/) defines the deployment, resource link and launch claims. The [AGS endpoint claim](https://www.imsglobal.org/spec/lti-ags/v2p0) defines when the single line item URL is available.

## Launch and session

The [local prototype](../README.md) stops after checking a synthetic launch in one process. The following steps describe the Moodle deployment.

1. Resolve the registered platform and target. Treat the initial OpenID Connect request as unsigned. Store a short-lived, browser-bound state and nonce on the server.
2. Check the returned state and validate the ID token with the registered platform keys. Restrict accepted algorithms. Verify issuer, audience, authorized party where applicable, time claims, nonce, deployment, message type, version and matching target. Consume the challenge atomically in PostgreSQL so two web processes cannot accept the same launch.
3. Require a known resource link, subject and permitted role. Scope the learner to `(issuer, client_id, deployment_id, resource_link.id, sub)`. Never trust an owner, grade destination or exam mode sent by the editor.
4. Rotate the session. Use secure HTTP-only cookies, protect writes against cross-site request forgery and check resource ownership on every request. Test the cross-site launch POST separately from ordinary form submissions. Keep instructor actions separate from learner permissions.

Use the [1EdTech security framework](https://www.imsglobal.org/spec/security/v1p0/) and [OpenID Connect token validation rules](https://openid.net/specs/openid-connect-core-1_0.html). Test key rotation, expired or repeated launches, a valid token for a different deployment and a second student requesting the first student's receipt.

## Supervised exams at UTN Delta

The [Facultad Regional Delta campus](https://frd.cvg.utn.edu.ar/) links to Moodle and appears in [UTN's CVG network](https://www.utn.edu.ar/es/secretaria-tic/servicios/tic-servicios/campus-virtual-global). The public site does not establish its installed version, enabled LTI services or permissions for registration. Confirm these in an authorized test course. Scope grade return to the Moodle gradebook. The university's academic records system is separate.

[Moodle's built-in SEB settings apply to Quiz](https://docs.moodle.org/en/Safe_Exam_Browser). An External tool needs its own gate. Use the same editor for practice and exams. Resolve the mode from the stored activity binding. Reject requests for an exam through practice routes.

### One launch page, two operating systems

Test the latest stable SEB releases on Windows and macOS. The research snapshot on 2026-12-19 found [Windows 3.10.3](https://safeexambrowser.org/windows/win_release_notes_en.html) and [macOS 3.7.2](https://safeexambrowser.org/macosx/mac_release_notes_en.html). Recheck [current releases](https://www.safeexambrowser.org/download_en.html) before each rehearsal. Freeze the tested build and settings for the exam. Allow the required Moodle, identity provider and tool origins. Keep approved key pairs per exam and build outside the repository, page, logs and screenshots.

The [SEB JavaScript API](https://safeexambrowser.org/developer/seb-config-key.html) exposes hashes for the **page URL**. Modern macOS WKWebView cannot send the native SEB headers. Use the following common path on both systems.

1. Allow the minimum LTI authentication exchange and an empty launch page. Its only purpose is to obtain SEB evidence. Expose no problem, learner details, editor data, tests, grade or action. A short-lived, single-use launch ticket opens a unique page bound to the validated session. Ticket expiry does not end that session.
2. Read the Browser Exam Key and Config Key hashes through the SEB API. Carry both in application headers on every protected request. Keep the document URL stable. Bind server verification to the exact recorded public page URL, including its query and excluding the fragment. Do not compare these values to a different API URL.
3. On each request, validate both values against the approved pair, the active launch, session, role, activity and window. Check the problem, drafts, visible runs, polling, hand-ins, attempt history, receipts and grades. Never promote a one-time check to a session-wide exemption. Reject missing, malformed, repeated or mismatched header fields. Block ordinary browsers and unsupported clients.
4. Keep protected data behind authenticated requests. Disable shared caching. Trust only the configured proxy when reconstructing public URLs. End the page binding on logout, session expiry or relaunch. A fresh launch restores the last saved draft during the exam. Keep CSRF checks and supervision. Page hashes do not authenticate a request body or prove physical presence.

The [Windows manual](https://safeexambrowser.org/windows/win_usermanual_en.html) describes key changes across settings and builds. If native headers are enabled, check the [Browser Exam Key request hash](https://safeexambrowser.org/developer/documents/SEB-Specification-BrowserExamKey.pdf) and [Config Key request hash](https://safeexambrowser.org/developer/seb-config-key.html) against the requested URL separately. Never substitute a page hash for a native request hash.

Before opening, reveal no problem or tests. After closing, allow authenticated read-only receipt, attempt and grade recovery. An exact hand-in retry can retrieve its committed receipt. Apply the [server admission rule](concurrency.md) to new hand-ins, draft changes and visible runs. Test a changed client clock, a valid session without keys, wrong settings, an old launch URL, direct API access and a relaunch after close. Tool key discovery and server-to-server grade exchange are outside browser access.

## Grade delivery after logout

Store the validated line item URL, registration, granted scopes, learner ID and grade scale. Restrict service destinations to the registered platform. A sender uses the tool's private key and OAuth client credentials to obtain a scoped token independently of the student's session.

Post an [AGS Score](https://www.imsglobal.org/spec/lti-ags/v2p0) for the first completed grade, including zero, and each strict improvement. Include `userId`, `scoreGiven`, `scoreMaximum` and a UTC timestamp. Use `FullyGraded` for an authoritative best grade. [Moodle 5.1 clears a score with other grading statuses](https://github.com/moodle/moodle/blob/MOODLE_501_STABLE/public/mod/lti/service/gradebookservices/classes/local/resources/scores.php#L191-L196).

For the first send of each score, set activity progress to `Submitted` while more attempts are possible and `Completed` if the window has closed. Closing alone sends no score. A learner with no later improvement may therefore remain at `Submitted` in Moodle. The pilot relies on the gradebook value, independent of Moodle activity completion. Verify this choice with the course administrator.

Showing grades can give feedback on hidden tests. Keep hidden inputs, expected answers and individual case results private.

1. Claim the oldest unresolved improvement per line item and learner. Persist its payload and timestamp before sending. Serialize sends without holding a database transaction open across HTTP. Track delivery separately from grading.
2. Give distinct updates strictly increasing timestamps. [Moodle 4.5](https://github.com/moodle/moodle/blob/MOODLE_405_STABLE/mod/lti/service/gradebookservices/classes/local/resources/scores.php#L183-L190) and [Moodle 5.1](https://github.com/moodle/moodle/blob/MOODLE_501_STABLE/public/mod/lti/service/gradebookservices/classes/local/resources/scores.php#L183-L190) can reject equal or earlier timestamps with HTTP 409 at whole-second resolution. Test adjacent improvements on the installed version. Space sends when needed. Never invent future times.
3. Retry definite transient failures with bounded backoff. Treat a lost response, abandoned send or 409 as uncertain. If `result.readonly` is granted, compare the same learner, column and normalized score. Reconcile a match. Hold later events for this learner until the earlier write is resolved. Escalate missing permission, conflicting scores or unresolved delivery to staff. Preserve the original timestamp on retries.
4. Rehearse a lost reply after Moodle accepts a score and a manual instructor override. Never overwrite a correction blindly. The tool can guarantee a unique local event per improvement. End-to-end delivery depends on Moodle's response and reconciliation behavior.
