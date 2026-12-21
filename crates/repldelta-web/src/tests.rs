use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::{Body, to_bytes};
use axum::http::header::{CONTENT_TYPE, LOCATION, REFERRER_POLICY};
use axum::http::{Method, Request};
use jsonwebtoken::EncodingKey;
use rand::rngs::OsRng;
use rsa::RsaPrivateKey;
use rsa::pkcs1::EncodeRsaPrivateKey as _;
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt as _;
use url::Url;

use super::*;

#[path = "../tests/support/mod.rs"]
mod fixtures;
use fixtures::*;

const INSTRUCTOR: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#Instructor";
const AGS_ENDPOINT_CLAIM: &str = "https://purl.imsglobal.org/spec/lti-ags/claim/endpoint";
const AGS_SCORE_SCOPE: &str = "https://purl.imsglobal.org/spec/lti-ags/scope/score";
const RESOURCE_LINK_ID: &str = "private-synthetic-resource";

fn registration() -> TestResult<Registration> {
    let config: RegistrationConfig = serde_json::from_value(registration_json()?)?;
    Ok(Registration::try_from(config)?)
}

fn router(pool: PgPool) -> TestResult<Router> {
    Ok(app(registration()?, pool))
}

async fn login_response(
    app: &Router,
    method: Method,
    params: &[(&str, &str)],
) -> TestResult<Response> {
    let data = form_data(params);
    let request = if method == Method::GET {
        Request::get(format!("/lti/login?{data}")).body(Body::empty())?
    } else {
        Request::post("/lti/login")
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(data))?
    };
    Ok(app.clone().oneshot(request).await?)
}

async fn login(app: &Router, method: Method) -> TestResult<LoginResponse> {
    let response = login_response(app, method, &LOGIN).await?;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
    assert_eq!(response.headers()[REFERRER_POLICY], "no-referrer");
    LoginResponse::from_headers(response.headers())
}

async fn callback(
    app: Router,
    state: &str,
    token: &str,
    cookie: Option<&str>,
) -> TestResult<Response> {
    let mut request =
        Request::post("/lti/launch").header(CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(cookie) = cookie {
        request = request.header(COOKIE, cookie);
    }
    Ok(app
        .oneshot(request.body(Body::from(form_data(&[
            ("state", state),
            ("id_token", token),
        ])))?)
        .await?)
}

#[sqlx::test(migrations = "../../db/migrations")]
async fn login_redirects_to_platform_and_creates_independent_browser_challenges(
    pool: PgPool,
) -> TestResult {
    let app = router(pool)?;
    let get = login(&app, Method::GET).await?;
    let post = login(&app, Method::POST).await?;
    for attempt in [&get, &post] {
        assert_eq!(attempt.url.origin(), Url::parse(ISSUER)?.origin());
        assert_eq!(attempt.url.path(), "/auth");
        for (parameter, value) in [
            ("tenant", "demo"),
            ("scope", "openid"),
            ("response_type", "id_token"),
            ("response_mode", "form_post"),
            ("prompt", "none"),
            ("client_id", CLIENT),
            ("redirect_uri", REDIRECT),
            LOGIN[1],
            LOGIN[5],
        ] {
            assert_eq!(attempt.field(parameter)?, value);
        }
        let state = attempt.field("state")?;
        let nonce = attempt.field("nonce")?;
        let (name, secret) = attempt
            .cookie_pair()?
            .split_once('=')
            .ok_or("invalid cookie")?;
        assert_eq!(name, format!("__Host-lti-{state}"));
        assert_ne!(state, nonce);
        assert_ne!(state, secret);
        assert_ne!(nonce, secret);
        for directive in [
            "Path=/",
            "Secure",
            "HttpOnly",
            "SameSite=None",
            "Max-Age=300",
        ] {
            assert!(attempt.cookie.split("; ").any(|item| item == directive));
        }
    }
    assert_ne!(get.field("state")?, post.field("state")?);
    assert_ne!(get.field("nonce")?, post.field("nonce")?);
    assert_ne!(
        get.cookie_pair()?.split_once('=').map(|(_, value)| value),
        post.cookie_pair()?.split_once('=').map(|(_, value)| value)
    );

    let minimal = login_response(&app, Method::GET, &LOGIN[..3]).await?;
    assert_eq!(minimal.status(), StatusCode::SEE_OTHER);
    let url = Url::parse(minimal.headers()[LOCATION].to_str()?)?;
    assert!(!url.query_pairs().any(|(key, _)| key == "lti_message_hint"));
    Ok(())
}

#[sqlx::test(migrations = "../../db/migrations")]
async fn login_rejects_mismatched_identifiers_target_and_missing_hints(pool: PgPool) -> TestResult {
    let app = router(pool)?;
    for (key, value) in [
        ("iss", "https://another.example.test"),
        ("login_hint", ""),
        ("target_link_uri", REDIRECT),
        (
            "target_link_uri",
            "http://tool.example.test/activity?mode=synthetic",
        ),
        ("client_id", "another-client"),
        ("lti_deployment_id", "another-deployment"),
        ("lti_message_hint", ""),
    ] {
        let params: Vec<_> = LOGIN
            .into_iter()
            .map(|(name, original)| (name, if name == key { value } else { original }))
            .collect();
        let response = login_response(&app, Method::POST, &params).await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{key}");
        assert!(!response.headers().contains_key(LOCATION));
        assert!(!response.headers().contains_key(SET_COOKIE));
    }
    let mut duplicate = LOGIN.to_vec();
    duplicate.push(("iss", ISSUER));
    assert_eq!(
        login_response(&app, Method::GET, &duplicate)
            .await?
            .status(),
        StatusCode::BAD_REQUEST
    );
    Ok(())
}

#[sqlx::test(migrations = "../../db/migrations")]
async fn rejects_cross_use_and_consumes_a_valid_callback(pool: PgPool) -> TestResult {
    let app = router(pool.clone())?;
    let first = login(&app, Method::GET).await?;
    let second = login(&app, Method::POST).await?;
    let state = first.field("state")?;
    let token = token(&claims(first.field("nonce")?)?, Some(KID), &platform()?.key)?;
    let first_cookie = first.cookie_pair()?;
    let second_cookie = second.cookie_pair()?;
    let (_, wrong_secret) = second_cookie.split_once('=').ok_or("invalid cookie")?;
    let forged = format!("__Host-lti-{state}={wrong_secret}");
    let duplicate = format!("{first_cookie}; {first_cookie}");
    for cookie in [None, Some(second_cookie), Some(&forged), Some(&duplicate)] {
        let response = callback(app.clone(), state, &token, cookie).await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(!response.headers().contains_key(SET_COOKIE));
        assert_eq!(
            to_bytes(response.into_body(), 128).await?,
            "LTI request rejected."
        );
    }
    let wrong_nonce = callback(
        app.clone(),
        second.field("state")?,
        &token,
        Some(second_cookie),
    )
    .await?;
    assert_eq!(wrong_nonce.status(), StatusCode::BAD_REQUEST);
    sqlx::query!("ALTER TABLE lti_sessions ADD CONSTRAINT test_reject_session CHECK (false)")
        .execute(&pool)
        .await?;
    let failed = callback(app.clone(), state, &token, Some(first_cookie)).await?;
    assert_eq!(failed.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(!failed.headers().contains_key(SET_COOKIE));
    sqlx::query!("ALTER TABLE lti_sessions DROP CONSTRAINT test_reject_session")
        .execute(&pool)
        .await?;
    let successful = callback(app.clone(), state, &token, Some(first_cookie)).await?;
    assert_eq!(successful.status(), StatusCode::OK);
    assert_eq!(successful.headers()[CACHE_CONTROL], "no-store");
    assert_eq!(
        successful.headers()[CONTENT_TYPE],
        "text/html; charset=utf-8"
    );
    assert!(
        successful
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .any(|cookie| {
                cookie.to_str().is_ok_and(|value| {
                    value.starts_with(&format!("__Host-lti-{state}=;"))
                        && value.contains("Max-Age=0")
                })
            })
    );
    let body = to_bytes(successful.into_body(), 4096).await?;
    let body = std::str::from_utf8(&body)?;
    assert!(body.contains("<h1>LTI launch accepted.</h1>"));
    assert!(body.contains("Safe Exam Browser page hashes unavailable."));
    let replay = callback(app, state, &token, Some(first_cookie)).await?;
    assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
    assert!(
        ags_store::select_grant(&pool, &registration()?, SUBJECT, RESOURCE_LINK_ID)
            .await
            .is_err()
    );
    Ok(())
}

#[sqlx::test(migrations = "../../db/migrations")]
async fn selects_only_a_unique_live_grant_from_an_accepted_callback(pool: PgPool) -> TestResult {
    let mut config = registration_json()?;
    config["ags"] = json!({
        "token_endpoint": format!("{ISSUER}/token"),
        "service_origin": ISSUER,
    });
    let registration = || -> TestResult<Registration> {
        Ok(Registration::try_from(serde_json::from_value::<
            RegistrationConfig,
        >(config.clone())?)?)
    };
    let trusted: Registration = registration()?;
    let app = app(registration()?, pool.clone());
    let lineitem = format!("{ISSUER}/lineitems/42?type_id=7");

    for _ in 0..2 {
        let login = login(&app, Method::GET).await?;
        let state = login.field("state")?;
        let mut launch = claims(login.field("nonce")?)?;
        launch[AGS_ENDPOINT_CLAIM] = json!({
            "lineitem": lineitem,
            "scope": [AGS_SCORE_SCOPE, "unrecognized-profile-scope"],
        });
        let signed = token(&launch, Some(KID), &platform()?.key)?;
        assert_eq!(
            callback(app.clone(), state, &signed, None).await?.status(),
            StatusCode::BAD_REQUEST
        );
        let accepted = callback(app.clone(), state, &signed, Some(login.cookie_pair()?)).await?;
        assert_eq!(accepted.status(), StatusCode::OK);
    }

    let select = || ags_store::select_grant(&pool, &trusted, SUBJECT, RESOURCE_LINK_ID);
    assert_eq!(
        select()
            .await
            .err()
            .ok_or("ambiguous grant selected")?
            .to_string(),
        "multiple live AGS grants for the expected launch"
    );
    sqlx::query!(
        "UPDATE lti_sessions SET expires_at = statement_timestamp()
         WHERE session_secret_digest = (
             SELECT session_secret_digest FROM lti_sessions ORDER BY expires_at LIMIT 1
         )"
    )
    .execute(&pool)
    .await?;
    let grant = select().await?;
    assert_eq!(grant.lineitem, lineitem);
    assert_eq!(grant.scopes, [AGS_SCORE_SCOPE]);
    for (subject, resource) in [
        ("other-subject", RESOURCE_LINK_ID),
        (SUBJECT, "other-resource"),
    ] {
        assert!(
            ags_store::select_grant(&pool, &trusted, subject, resource)
                .await
                .is_err()
        );
    }
    config["deployment_id"] = json!("other-deployment");
    let other = Registration::try_from(serde_json::from_value::<RegistrationConfig>(config)?)?;
    assert!(
        ags_store::select_grant(&pool, &other, SUBJECT, RESOURCE_LINK_ID)
            .await
            .is_err()
    );
    sqlx::query!("UPDATE lti_sessions SET expires_at = statement_timestamp()")
        .execute(&pool)
        .await?;
    assert!(select().await.is_err());
    Ok(())
}

#[sqlx::test(migrations = "../../db/migrations")]
async fn rejects_invalid_token_signatures_and_signed_claim_mismatches(pool: PgPool) -> TestResult {
    let app = router(pool)?;
    let login = login(&app, Method::GET).await?;
    let state = login.field("state")?;
    let nonce = login.field("nonce")?;
    let cookie = Some(login.cookie_pair()?);
    let valid = claims(nonce)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let platform = platform()?;
    let other_key = RsaPrivateKey::new(&mut OsRng, 2048)?;
    let other_key = EncodingKey::from_rsa_der(other_key.to_pkcs1_der()?.as_bytes());
    for (kid, key) in [
        (None, &platform.key),
        (Some("unknown"), &platform.key),
        (Some(KID), &other_key),
    ] {
        let token = token(&valid, kid, key)?;
        assert_eq!(
            callback(app.clone(), state, &token, cookie).await?.status(),
            StatusCode::BAD_REQUEST
        );
    }

    for (claim, value) in [
        ("iss", json!("https://another.example.test")),
        ("iss", json!([ISSUER])),
        ("aud", json!("wrong-client")),
        ("aud", json!([CLIENT, "untrusted-client"])),
        ("azp", json!("wrong-client")),
        ("iat", json!(now - 301)),
        ("iat", json!(now + 90)),
        ("nbf", json!(now + 90)),
        ("exp", json!(now - 1)),
        ("nonce", json!("wrong-nonce")),
        ("sub", json!(" ")),
        ("sub", json!("learner\0")),
        (DEPLOYMENT_CLAIM, json!("wrong-deployment")),
        (TARGET_CLAIM, json!(REDIRECT)),
        (TYPE_CLAIM, json!("LtiDeepLinkingRequest")),
        (VERSION_CLAIM, json!("1.0.0")),
        (RESOURCE_CLAIM, json!({"id": ""})),
        (RESOURCE_CLAIM, json!({"id": "resource\0"})),
        (ROLES_CLAIM, json!([INSTRUCTOR])),
    ] {
        let mut invalid = valid.clone();
        invalid[claim] = value;
        let token = token(&invalid, Some(KID), &platform.key)?;
        assert_eq!(
            callback(app.clone(), state, &token, cookie).await?.status(),
            StatusCode::BAD_REQUEST,
            "{claim}"
        );
    }

    let mut valid = valid;
    valid["aud"] = json!([CLIENT]);
    valid["azp"] = json!(CLIENT);
    let valid = token(&valid, Some(KID), &platform.key)?;
    assert_eq!(
        callback(app, state, &valid, cookie).await?.status(),
        StatusCode::OK
    );
    Ok(())
}

#[sqlx::test(migrations = "../../db/migrations")]
async fn limits_active_challenges_and_reclaims_capacity_at_expiry(pool: PgPool) -> TestResult {
    let app = router(pool.clone())?;
    let first = login(&app, Method::GET).await?;
    let state = first.field("state")?;
    let signed = token(&claims(first.field("nonce")?)?, Some(KID), &platform()?.key)?;
    let cookie = Some(first.cookie_pair()?);

    for _ in 1..1024 {
        assert_eq!(
            login_response(&app, Method::GET, &LOGIN).await?.status(),
            StatusCode::SEE_OTHER
        );
    }
    assert_eq!(
        login_response(&app, Method::GET, &LOGIN).await?.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    sqlx::query!("UPDATE lti_launch_challenges SET expires_at = clock_timestamp()")
        .execute(&pool)
        .await?;
    assert_eq!(
        callback(app.clone(), state, &signed, cookie)
            .await?
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        login_response(&app, Method::GET, &LOGIN).await?.status(),
        StatusCode::SEE_OTHER
    );
    Ok(())
}

#[sqlx::test(migrations = "../../db/migrations")]
async fn rejects_a_challenge_that_expires_while_the_callback_waits(pool: PgPool) -> TestResult {
    let app = router(pool.clone())?;
    let login = login(&app, Method::GET).await?;
    let state = login.field("state")?;
    let cookie = login.cookie_pair()?;
    let signed = token(&claims(login.field("nonce")?)?, Some(KID), &platform()?.key)?;

    sqlx::query!(
        "UPDATE lti_launch_challenges SET expires_at = clock_timestamp() + interval '4 seconds'"
    )
    .execute(&pool)
    .await?;
    let mut blocker = pool.begin().await?;
    let _ = sqlx::query_scalar!("SELECT state FROM lti_launch_challenges FOR UPDATE")
        .fetch_one(&mut *blocker)
        .await?;

    let (response, released) =
        tokio::join!(callback(app, state, &signed, Some(cookie)), async move {
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    let waiting = sqlx::query!(
                        r#"SELECT EXISTS (
                        SELECT 1 FROM pg_stat_activity
                        WHERE datname = current_database() AND wait_event_type = 'Lock'
                    ) AS "waiting!""#,
                    )
                    .fetch_one(&pool)
                    .await?;
                    if waiting.waiting {
                        return Ok::<(), sqlx::Error>(());
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await??;
            let _ = sqlx::query_scalar!(
                "SELECT pg_sleep_until(expires_at) IS NULL AS waited FROM lti_launch_challenges"
            )
            .fetch_one(&mut *blocker)
            .await?;
            blocker.rollback().await?;
            Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
        });
    released?;
    let response = response?;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(!response.headers().contains_key(SET_COOKIE));
    Ok(())
}

#[test]
fn validates_the_public_example_and_rejects_invalid_registration() -> TestResult {
    let example: RegistrationConfig =
        serde_json::from_str(include_str!("../examples/registration.json"))?;
    Registration::try_from(example)?;

    let mut config = registration_json()?;
    config["target_link_uri"] = json!("http://tool.example.test/activity");
    let parsed: RegistrationConfig = serde_json::from_value(config)?;
    assert!(Registration::try_from(parsed).is_err());

    let mut config = registration_json()?;
    let public_key = platform()?.jwk.clone();
    config["jwks"]["keys"] = json!([public_key, public_key]);
    let parsed: RegistrationConfig = serde_json::from_value(config)?;
    assert!(Registration::try_from(parsed).is_err());
    Ok(())
}

#[test]
fn verified_launch_exposes_scoped_identity_and_allowlisted_roles() -> TestResult {
    let nonce = "synthetic-launch-nonce";
    let mut claims = claims(nonce)?;
    claims[ROLES_CLAIM] = json!([INSTRUCTOR, LEARNER]);
    let signed = token(&claims, Some(KID), &platform()?.key)?;
    let verified = registration()?.verify_launch(&signed, nonce)?;

    assert_eq!(verified.registration_scope(), (ISSUER, CLIENT, DEPLOYMENT));
    assert_eq!(verified.resource_link_id(), "private-synthetic-resource");
    assert_eq!(verified.subject(), SUBJECT);
    assert_eq!(verified.allowed_roles(), [LEARNER]);
    Ok(())
}

mod workspace;
