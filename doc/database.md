# PostgreSQL for LTI launches

[PR01](../ROADMAP.md#pr01-implement-the-rust-lti-13-adapter) requires two web processes to agree on which callback opened a session. Both use the same manual registration and PostgreSQL database. Each process owns a bounded SQLx pool. The LTI library stays independent of storage.

## From login to session

1. Validate the login against the registration before allocating a challenge. Generate independent random values for state, nonce and the browser secret. Key the challenge by the decoded 32-byte state. Store a unique nonce, the SHA-256 digest of the browser secret, the issuer, client ID, deployment ID, target URI and a five-minute expiry set by PostgreSQL. Commit before redirecting to Moodle.
2. Enforce the 1,024 outstanding challenge limit across processes. Serialize admissions in a short transaction. Under Read Committed, acquire a transaction advisory lock in a separate statement before purging expired challenges and sessions, counting live challenges and inserting. The count then sees the previous admission's commit. Callbacks need no admission lock.
3. Require exactly one matching browser cookie. Read the live challenge for the configured registration and target, then compare the browser secret digest in constant time. Release the connection while the LTI library verifies the signed token against the expected nonce and registration. A failed check leaves the challenge available for a valid callback.
4. Lock the challenge row before the final expiry check. Recheck state, nonce, browser binding, registration and target. Delete the challenge only if its expiry is strictly later than the database clock. Only a returned row authorizes session insertion. A competing callback waits for the lock. After a commit it finds no row. After a rollback it can succeed only if the challenge is still live.
5. Copy the matched registration scope and launch state from the consumed row. Take the resource link, subject and allowed roles from `VerifiedLaunch`. PostgreSQL requires a unique launch state and at least one role per session. Give the session a one-hour lifetime and a fresh opaque secret. Persist only the secret's SHA-256 digest. Keep ID tokens and raw cookies out of storage and logs.

After commit, clear the challenge cookie and issue the session cookie. Both are Secure and HttpOnly. The challenge cookie uses SameSite=None for Moodle's cross-site POST. The session cookie uses SameSite=Lax for the top-level workspace.

For an authorized learner, the session insert also records the validated AGS line item and the permitted score and result scopes. The [synthetic sender](ags.md) looks up that grant by registration, subject and resource link after the browser closes. A missing grant leaves the launch usable without grade access. The session table stores no OAuth access token or signing key.

Reject invalid, expired and replayed callbacks with HTTP 400. Report storage failures or exhausted capacity with HTTP 503. A failed session insert rolls back consumption. A lost commit reply can leave a session the browser never received. Start a fresh login in that case. Never issue a replacement session on replay.

## Verification

Follow the [workspace SQLx workflow](runner.md#postgresql-across-the-workspace). Apply versioned migrations to a disposable database, check the committed query metadata online and compile separately offline. Keep bound queries and row validation in the web storage module.

Give each race test an isolated migrated database. The two child processes need committed data visible across connections, so a test transaction on one connection cannot isolate this test. Use synthetic keys and claims, separate loopback ports and bounded startup waits. Stop both processes before releasing the database, including on failure.

Initiate login once. Release two requests together with the same state, token and original cookie, one per process. Require one success, one rejection, one session cookie, one persisted session with the verified scope and no remaining challenge. Replay the original request and check that the count stays at one. Separately check that a wrong cookie or invalid token permits a subsequent valid callback and that expiry between lookup and consumption prevents a session.
