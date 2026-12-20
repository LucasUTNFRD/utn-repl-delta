use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use openssl::rsa::Rsa;
use repldelta_lti::ags::{ActivityProgress, AgsClient, AgsError};
use repldelta_lti::{Registration, RegistrationConfig, VerifiedLaunch};
use serde::Deserialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use url::{Url, form_urlencoded};

#[path = "support/https.rs"]
mod https;
#[allow(dead_code)]
mod support;
#[path = "../src/synthetic_ags.rs"]
mod synthetic_ags;
use https::{Platform, Reply, Request};
use support::{CLIENT, KID, TestResult, claims, platform, registration_json, token};

const ENDPOINT_CLAIM: &str = "https://purl.imsglobal.org/spec/lti-ags/claim/endpoint";
const SCORE_SCOPE: &str = "https://purl.imsglobal.org/spec/lti-ags/scope/score";
const RESULT_SCOPE: &str = "https://purl.imsglobal.org/spec/lti-ags/scope/result.readonly";
const ASSERTION_TYPE: &str = "urn:ietf:params:oauth:client-assertion-type:jwt-bearer";
const SCORE_MEDIA: &str = "application/vnd.ims.lis.v1.score+json";
const RESULT_MEDIA: &str = "application/vnd.ims.lis.v2.resultcontainer+json";
const SUBJECT: &str = "synthetic /? learner&+";
const TOOL_KID: &str = "synthetic-tool-key";
const AUDIENCE: &str = "https://moodle.example.test/oauth-audience";
const BEARER: &str = "private-synthetic-token";
const SECRET_BODY: &str = "private-synthetic-upstream-body";
const LINE_ITEM_PATH: &str = "/gradebook/lineitems/42/lineitem?type_id=17";

struct ToolKey {
    pem: String,
    verification_key: DecodingKey,
}

fn tool_key() -> TestResult<&'static ToolKey> {
    static KEY: OnceLock<TestResult<ToolKey>> = OnceLock::new();
    KEY.get_or_init(|| {
        let key = Rsa::generate(2048)?;
        Ok(ToolKey {
            pem: String::from_utf8(key.private_key_to_pem()?)?,
            verification_key: DecodingKey::from_rsa_components(
                &URL_SAFE_NO_PAD.encode(key.n().to_vec()),
                &URL_SAFE_NO_PAD.encode(key.e().to_vec()),
            )?,
        })
    })
    .as_ref()
    .map_err(|error| error.to_string().into())
}

fn registration(platform: &Platform) -> TestResult<Registration> {
    let mut config = registration_json()?;
    config["ags"] = json!({
        "token_endpoint": format!("{}/token", platform.origin),
        "token_audience": AUDIENCE,
        "service_origin": platform.origin,
    });
    let config: RegistrationConfig = serde_json::from_value(config)?;
    Ok(Registration::try_from(config)?)
}

fn client<'a>(registration: &'a Registration, platform: &Platform) -> TestResult<AgsClient<'a>> {
    Ok(AgsClient::new(
        registration,
        TOOL_KID,
        tool_key()?.pem.as_bytes(),
        std::slice::from_ref(&platform.root),
    )?)
}

fn line_item(platform: &Platform) -> String {
    format!("{}{LINE_ITEM_PATH}", platform.origin)
}

fn launch(
    registration: &Registration,
    line_item: &str,
    scopes: &[&str],
    subject: &str,
) -> TestResult<VerifiedLaunch> {
    let nonce = "synthetic-ags-nonce";
    let mut claims = claims(nonce)?;
    claims["sub"] = json!(subject);
    claims[ENDPOINT_CLAIM] = json!({ "scope": scopes, "lineitem": line_item });
    let id_token = token(&claims, Some(KID), &platform()?.key)?;
    Ok(registration.verify_launch(&id_token, nonce)?)
}

fn json_reply(media_type: &'static str, body: &Value) -> Reply {
    Reply {
        status: "200 OK",
        headers: vec![("Content-Type", media_type.into())],
        body: body.to_string(),
    }
}

fn access_token(scope: &str) -> Reply {
    json_reply(
        "application/json",
        &json!({ "access_token": BEARER, "token_type": "Bearer", "expires_in": 300, "scope": scope }),
    )
}

fn accepted_score() -> Reply {
    Reply {
        status: "204 No Content",
        headers: vec![],
        body: String::new(),
    }
}

#[derive(Clone, Deserialize)]
struct Assertion {
    iss: String,
    sub: String,
    iat: u64,
    exp: u64,
    jti: String,
}

fn token_request(request: &Request, scope: &str) -> TestResult<String> {
    assert_eq!(request.method, "POST");
    assert_eq!(request.target, "/token");
    assert_eq!(
        request.headers["content-type"],
        "application/x-www-form-urlencoded"
    );
    assert!(!request.headers.contains_key("authorization"));
    let form: BTreeMap<_, _> = form_urlencoded::parse(request.body.as_bytes()).collect();
    assert_eq!(form.len(), 4);
    assert_eq!(form["grant_type"], "client_credentials");
    assert_eq!(form["scope"], scope);
    assert_eq!(form["client_assertion_type"], ASSERTION_TYPE);
    let assertion = form["client_assertion"].as_bytes();
    let header = decode_header(assertion)?;
    assert_eq!(header.alg, Algorithm::RS256);
    assert_eq!(header.kid.as_deref(), Some(TOOL_KID));
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[AUDIENCE]);
    validation.set_required_spec_claims(&["aud", "exp", "iss", "sub"]);
    let claims = decode::<Assertion>(assertion, &tool_key()?.verification_key, &validation)?.claims;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    assert_eq!(claims.iss, CLIENT);
    assert_eq!(claims.sub, CLIENT);
    assert!(claims.iat <= now && now - claims.iat <= 30);
    assert!(claims.exp > now && claims.exp <= claims.iat + 300);
    assert_ne!(claims.jti, "");
    Ok(claims.jti)
}

fn timestamp() -> TestResult<OffsetDateTime> {
    Ok(OffsetDateTime::from_unix_timestamp(1_767_225_600)?)
}

fn score_request(request: &Request, score: f64, progress: &str) -> TestResult<String> {
    assert_eq!(request.method, "POST");
    assert_eq!(
        request.target,
        "/gradebook/lineitems/42/lineitem/scores?type_id=17"
    );
    assert_eq!(request.headers["content-type"], SCORE_MEDIA);
    let authorized = request.headers["authorization"] == format!("Bearer {BEARER}");
    assert!(authorized, "unexpected bearer authorization");
    let mut body: Value = serde_json::from_str(&request.body)?;
    let scored_at = body
        .as_object_mut()
        .and_then(|score| score.remove("timestamp"));
    assert_eq!(
        body,
        json!({
            "userId": SUBJECT, "scoreGiven": score, "scoreMaximum": 100.0,
            "activityProgress": progress, "gradingProgress": "FullyGraded",
        })
    );
    Ok(scored_at
        .as_ref()
        .and_then(Value::as_str)
        .ok_or("missing score timestamp")?
        .to_owned())
}

fn results_request(request: &Request, subject: &str) -> TestResult {
    assert_eq!(request.method, "GET");
    assert_eq!(request.headers["accept"], RESULT_MEDIA);
    let authorized = request.headers["authorization"] == format!("Bearer {BEARER}");
    assert!(authorized, "unexpected bearer authorization");
    if !request.body.is_empty() {
        return Err("result request included a body".into());
    }
    let url = Url::parse(&format!("https://moodle.example.test{}", request.target))?;
    assert_eq!(url.path(), "/gradebook/lineitems/42/lineitem/results");
    let query = url.query_pairs().into_owned().collect::<Vec<_>>();
    assert_eq!(
        query,
        [
            ("type_id".into(), "17".into()),
            ("user_id".into(), subject.into()),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn sends_two_scores_and_reads_the_result_over_https() -> TestResult {
    let host = Platform::start(|origin| {
        [
            access_token(SCORE_SCOPE),
            accepted_score(),
            access_token(SCORE_SCOPE),
            accepted_score(),
            access_token(RESULT_SCOPE),
            json_reply(
                RESULT_MEDIA,
                &json!([{
                    "id": "synthetic-result", "userId": SUBJECT,
                    "resultScore": 19, "resultMaximum": 20,
                    "scoreOf": format!("{origin}{LINE_ITEM_PATH}"),
                }]),
            ),
        ]
    })?;
    let registration = registration(&host)?;
    let client = client(&registration, &host)?;
    let launch = launch(
        &registration,
        &line_item(&host),
        &[SCORE_SCOPE, RESULT_SCOPE],
        SUBJECT,
    )?;
    let grant = registration
        .ags_grant(&launch)
        .ok_or("missing launch grant")?;
    let (issuer, client_id, deployment) = launch.registration_scope();
    let (issuer, client_id, deployment) = (
        issuer.to_owned(),
        client_id.to_owned(),
        deployment.to_owned(),
    );
    let subject = launch.subject().to_owned();
    let line_item = grant.line_item().to_owned();
    let scopes = grant.scopes().to_owned();
    drop(launch);
    let grant = registration.restore_ags_grant(
        (&issuer, &client_id, &deployment),
        &subject,
        &line_item,
        &scopes,
    )?;
    synthetic_ags::send(&client, &grant, true).await?;
    let mut assertion_ids = BTreeSet::new();
    assert!(assertion_ids.insert(token_request(&host.request()?, SCORE_SCOPE)?));
    let first = score_request(&host.request()?, 40.0, "Completed")?;
    assert!(assertion_ids.insert(token_request(&host.request()?, SCORE_SCOPE)?));
    let second = score_request(&host.request()?, 95.0, "Completed")?;
    assert_eq!(first.len(), 20);
    assert_eq!(second.len(), 20);
    assert!(first.ends_with('Z') && second.ends_with('Z'));
    assert!(first < second);
    assert!(assertion_ids.insert(token_request(&host.request()?, RESULT_SCOPE)?));
    results_request(&host.request()?, SUBJECT)?;
    Ok(())
}

#[tokio::test]
async fn distinguishes_moodle_no_grade_zero_and_another_user() -> TestResult {
    let host = Platform::start(|origin| {
        [
            access_token(RESULT_SCOPE),
            json_reply(
                RESULT_MEDIA,
                &json!([{ "id": "synthetic-result", "userId": 51 }]),
            ),
            access_token(RESULT_SCOPE),
            json_reply(
                RESULT_MEDIA,
                &json!([{
                    "id": "synthetic-result", "userId": 51, "resultScore": 0, "resultMaximum": 100,
                    "scoreOf": format!("{origin}{LINE_ITEM_PATH}"),
                }]),
            ),
            access_token(RESULT_SCOPE),
            json_reply(
                RESULT_MEDIA,
                &json!([{
                    "id": "synthetic-result", "userId": 52, "resultScore": 80, "resultMaximum": 100,
                    "scoreOf": format!("{origin}{LINE_ITEM_PATH}"),
                }]),
            ),
            access_token(RESULT_SCOPE),
            json_reply(
                RESULT_MEDIA,
                &json!([{
                    "id": "synthetic-result", "userId": 51, "resultScore": 0, "resultMaximum": 0,
                    "scoreOf": format!("{origin}{LINE_ITEM_PATH}"),
                }]),
            ),
        ]
    })?;
    let registration = registration(&host)?;
    let client = client(&registration, &host)?;
    let launch = launch(&registration, &line_item(&host), &[RESULT_SCOPE], "51")?;

    assert!(client.get_result(&launch).await?.is_none());
    let zero = client
        .get_result(&launch)
        .await?
        .ok_or("missing scored zero")?;
    assert_eq!(zero.score.to_bits(), 0.0_f64.to_bits());
    for _ in 0..2 {
        assert!(matches!(
            client.get_result(&launch).await,
            Err(AgsError::InvalidResponse)
        ));
    }
    for _ in 0..4 {
        token_request(&host.request()?, RESULT_SCOPE)?;
        results_request(&host.request()?, "51")?;
    }
    Ok(())
}

#[tokio::test]
async fn rejects_ungranted_scopes_and_unsafe_targets_before_oauth() -> TestResult {
    let host = Platform::start(|_| [access_token(SCORE_SCOPE), accepted_score()])?;
    let registration = registration(&host)?;
    let client = client(&registration, &host)?;
    let line_item = line_item(&host);
    let score_only = launch(&registration, &line_item, &[SCORE_SCOPE], SUBJECT)?;
    let result_only = launch(&registration, &line_item, &[RESULT_SCOPE], SUBJECT)?;
    let (issuer, client_id, _) = score_only.registration_scope();
    assert!(matches!(
        registration.restore_ags_grant(
            (issuer, client_id, "another-deployment"),
            SUBJECT,
            &line_item,
            &[SCORE_SCOPE.into()],
        ),
        Err(AgsError::Unauthorized)
    ));
    assert!(matches!(
        client.get_result(&score_only).await,
        Err(AgsError::Unauthorized)
    ));
    assert!(
        client
            .post_score(
                &result_only,
                40.0,
                100.0,
                timestamp()?,
                ActivityProgress::Completed
            )
            .await
            .is_err()
    );
    for target in [
        "https://another.example.test/lineitem".into(),
        line_item.replacen("https://", "http://", 1),
        format!("{line_item}&user_id=someone-else"),
    ] {
        if let Ok(untrusted) = launch(
            &registration,
            &target,
            &[SCORE_SCOPE, RESULT_SCOPE],
            SUBJECT,
        ) {
            assert!(client.get_result(&untrusted).await.is_err());
            assert!(
                client
                    .post_score(
                        &untrusted,
                        40.0,
                        100.0,
                        timestamp()?,
                        ActivityProgress::Completed
                    )
                    .await
                    .is_err()
            );
        }
    }
    assert!(matches!(
        client
            .post_score(
                &score_only,
                101.0,
                100.0,
                timestamp()?,
                ActivityProgress::Completed,
            )
            .await,
        Err(AgsError::InvalidScore)
    ));
    client
        .post_score(
            &score_only,
            40.0,
            100.0,
            timestamp()?,
            ActivityProgress::Submitted,
        )
        .await?;
    token_request(&host.request()?, SCORE_SCOPE)?;
    assert_eq!(
        score_request(&host.request()?, 40.0, "Submitted")?,
        "2026-01-01T00:00:00Z"
    );
    Ok(())
}

#[tokio::test]
async fn rejects_wrong_oauth_scope_and_redacts_upstream_denials() -> TestResult {
    let host = Platform::start(|_| {
        [
            access_token(RESULT_SCOPE),
            json_reply(
                "application/json",
                &json!({"access_token": BEARER, "token_type": "Bearer", "expires_in": 0, "scope": SCORE_SCOPE}),
            ),
            access_token(SCORE_SCOPE),
            Reply {
                status: "403 Forbidden",
                headers: vec![],
                body: format!("{SECRET_BODY} {BEARER} {SUBJECT}"),
            },
            access_token(SCORE_SCOPE),
            Reply {
                status: "409 Conflict",
                headers: vec![],
                body: String::new(),
            },
        ]
    })?;
    let registration = registration(&host)?;
    let client = client(&registration, &host)?;
    let launch = launch(&registration, &line_item(&host), &[SCORE_SCOPE], SUBJECT)?;
    for expected_status in [None, None, Some(403), Some(409)] {
        let result = client
            .post_score(
                &launch,
                40.0,
                100.0,
                timestamp()?,
                ActivityProgress::Submitted,
            )
            .await;
        let Err(error) = result else {
            return Err("unauthorized score succeeded".into());
        };
        assert!(match (&error, expected_status) {
            (AgsError::InvalidResponse, None) => true,
            (AgsError::ServiceStatus(status), Some(expected)) => *status == expected,
            _ => false,
        });
        let error = format!("{error} {error:?}");
        for private in [SECRET_BODY, SUBJECT, BEARER, host.origin.as_str()] {
            assert!(!error.contains(private));
        }
    }
    token_request(&host.request()?, SCORE_SCOPE)?;
    token_request(&host.request()?, SCORE_SCOPE)?;
    for _ in 0..2 {
        token_request(&host.request()?, SCORE_SCOPE)?;
        assert_eq!(
            score_request(&host.request()?, 40.0, "Submitted")?,
            "2026-01-01T00:00:00Z"
        );
    }
    Ok(())
}

#[tokio::test]
async fn refuses_redirects_from_token_and_grade_endpoints() -> TestResult {
    fn redirect() -> Reply {
        Reply {
            status: "307 Temporary Redirect",
            headers: vec![("Location", "/unexpected".into())],
            body: String::new(),
        }
    }

    let host = Platform::start(|_| [redirect(), access_token(RESULT_SCOPE), redirect()])?;
    let registration = registration(&host)?;
    let client = client(&registration, &host)?;
    let launch = launch(&registration, &line_item(&host), &[RESULT_SCOPE], SUBJECT)?;
    assert!(matches!(
        client.get_result(&launch).await,
        Err(AgsError::TokenStatus(307))
    ));
    assert!(matches!(
        client.get_result(&launch).await,
        Err(AgsError::ServiceStatus(307))
    ));
    token_request(&host.request()?, RESULT_SCOPE)?;
    token_request(&host.request()?, RESULT_SCOPE)?;
    results_request(&host.request()?, SUBJECT)?;
    Ok(())
}
