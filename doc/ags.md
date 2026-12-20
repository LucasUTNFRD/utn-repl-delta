# Moodle grade requests in PR01

The Rust adapter targets one existing Moodle grade column for the learner in a verified resource link launch. The caller must consume the browser challenge successfully before using that launch. A signed token alone does not establish that the callback won the replay check.

## Manual registration

A launch-only registration can omit `ags`. For the synthetic grade exercise, enable grade acceptance on a Moodle External tool activity with a maximum of 100. Configure these fields under `ags` from trusted site settings.

| Field | Value |
| --- | --- |
| `token_endpoint` | Moodle's HTTPS OAuth token URL, for example `https://moodle.example/mod/lti/token.php` |
| `token_audience` | Optional audience for the client assertion when the platform requires a value different from the token endpoint |
| `service_origin` | Exact HTTPS origin allowed to receive the bearer token, for example `https://moodle.example` |

Register the tool's public signing key with Moodle. Supply its key ID and corresponding private RSA key to the adapter on the server. Use an unencrypted PKCS#8 or PKCS#1 PEM file with restricted permissions and a 2048–8192 bit key. Keep private material outside the registration document, source control, browser responses and logs. The registration's `jwks` contains Moodle's public keys for verifying launches. It serves the opposite direction of trust.

## Request authorization

1. Match the verified issuer, client ID and deployment ID to the client registration. Require the learner role and take the user ID from the launch subject.
2. Use the signed [AGS endpoint claim](https://www.imsglobal.org/spec/lti-ags/v2p0) for the activity's `lineitem` and operation scopes. Require the registered service origin. A collection URL alone cannot identify the column. The platform is trusted to associate the signed line item with the resource link.
3. Request only the operation's scope through [OAuth client credentials](https://www.imsglobal.org/spec/security/v1p0/). Authenticate the tool with a fresh short-lived RS256 assertion bearing its key ID and a unique JWT ID. Use the client ID as issuer and subject. Keep the assertion at the token endpoint and send the access token only to the authorized service. Do not follow redirects.
4. Append the operation to the line item's path, retaining Moodle's query parameters. For example, a line item ending in `/42?type_id=7` yields `/42/scores?type_id=7` and `/42/results?type_id=7&user_id=123` for synthetic subject `123`.

| Operation | Required scope | Expected exchange |
| --- | --- | --- |
| Post a score | `https://purl.imsglobal.org/spec/lti-ags/scope/score` | POST a timestamped score with completed activity and fully graded status. |
| Read a result | `https://purl.imsglobal.org/spec/lti-ags/scope/result.readonly` | GET the result filtered by the launch subject. An empty result is distinct from a score of zero. |

Read permission is independent of write permission. Compare a returned score against its own maximum because Moodle may rescale it. Acknowledgment of a POST alone cannot establish what the instructor sees.

[Moodle 5.1's result serializer](https://github.com/moodle/moodle/blob/MOODLE_501_STABLE/public/mod/lti/service/gradebookservices/classes/local/service/gradebookservices.php#L587-L609) can return just `id` and `userId`. It omits `resultScore`, `resultMaximum` and `scoreOf` when PHP considers the final grade empty, which can include numeric zero. Treat an absent score as unknown. Only an explicit numeric zero establishes a reported zero. An omitted score cannot settle an ambiguous publication.

## Run the synthetic sender

Use a disposable test course. This command writes two grades. Migrate the database, set `DATABASE_URL` and launch the test activity once with the configured learner. Close the browser. Run the sender within the one-hour launch session. Supply the same registration file as the web server, the path to the tool key, the signing key ID and the expected LTI subject and resource link ID.

```sh
cargo run --locked -p repldelta-web --example synthetic_ags -- \
  "$REGISTRATION" "$TOOL_KEY_FILE" "$KEY_ID" "$SUBJECT" "$RESOURCE_LINK_ID" --read-results
```

Omit `--read-results` for a score-only grant. The sender requires a single matching live grant and checks the requested launch scopes before sending. It writes 40 then 95 on a 100-point scale to the same line item. After the first acknowledgment it waits one second and checks that UTC time advanced to a later second, following the [Moodle timestamp rule](moodle-seb.md#grade-delivery-after-logout).

With `--read-results`, the sender checks that the learner's reported result equals 95% of its maximum. A missing or different grade fails the check. If a request fails, check the gradebook before starting another run. A lost response can leave a recorded grade.

## Local evidence

The [HTTPS tests](../crates/repldelta-web/tests/ags.rs) verify the tool's assertion signature, audience, lifetime and unique ID. The synthetic platform receives 40 then 95 and returns 19 out of 20. The sender accepts that result as 95%. Separate [database tests](../crates/repldelta-web/src/tests.rs) check that the sender cannot select an expired, mismatched or ambiguous grant. The [rotation test](../crates/repldelta-web/tests/key_rotation.rs) checks a manual registration before, during and after an overlap between two platform signing keys.

## Moodle interoperability

The [Linux interoperability check](../tests/e2e/) uses stock Moodle and two synthetic learners. It closes the learner browser before sending 40 and 95 to the same column for each learner. The instructor checks the final grade and the harness checks Moodle’s grade history.

Moodle 4.5.8 grants result reads and scores together when grade synchronization is enabled. The harness narrows one verified grant in the disposable database to check that a score-only sender can still post. A separate request checks that Moodle denies result reads made with a score-only OAuth token. See the [PR01 results](results/pr01.md).

PR01 covers individual service requests. Durable publication, ordering, recovery after an ambiguous response and enforcement of best-score policy belong to PR07. Do not expose the adapter as a browser endpoint that accepts arbitrary scores or destinations.
