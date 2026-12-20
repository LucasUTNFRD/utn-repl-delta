use std::net::SocketAddr;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use axum::http::StatusCode;
use axum::http::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::{Client, Response};
use sha2::{Digest as _, Sha256};
use sqlx::{ConnectOptions as _, PgPool};
use tokio::io::{AsyncBufReadExt as _, BufReader};
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout};

mod support;
use support::{
    CLIENT, DEPLOYMENT, ISSUER, KID, LEARNER, LOGIN, LoginResponse, SUBJECT, TestResult, claims,
    form_data, platform, registration_json, token,
};

async fn start_web(registration: &Path, pool: &PgPool) -> TestResult<(Child, SocketAddr)> {
    let database_url = pool.connect_options().to_url_lossy();
    let mut child = Command::new(env!("CARGO_BIN_EXE_repldelta-web"))
        .arg(registration)
        .arg("0")
        .env("DATABASE_URL", database_url.as_str())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let stderr = child.stderr.as_mut().ok_or("missing web process stderr")?;
    let mut line = String::new();
    timeout(
        Duration::from_secs(10),
        BufReader::new(stderr).read_line(&mut line),
    )
    .await??;
    let address = line
        .trim()
        .strip_prefix("REPL-Delta listening on ")
        .ok_or("web process failed to report a listening address")?
        .parse()?;
    Ok((child, address))
}

async fn callback(
    client: &Client,
    address: SocketAddr,
    form: &str,
    cookie: &str,
) -> TestResult<Response> {
    Ok(client
        .post(format!("http://{address}/lti/launch"))
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(COOKIE, cookie)
        .body(form.to_owned())
        .send()
        .await?)
}

async fn wait_for_both_callbacks(pool: &PgPool) -> TestResult {
    timeout(Duration::from_secs(10), async {
        loop {
            let row = sqlx::query!(
                r#"
                SELECT count(*) AS "waiting!"
                FROM pg_stat_activity
                WHERE datname = current_database() AND wait_event_type = 'Lock'
                "#,
            )
            .fetch_one(pool)
            .await?;
            if row.waiting == 2 {
                return Ok::<(), sqlx::Error>(());
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .map_err(|_| "both web processes did not reach the locked challenge")??;
    Ok(())
}

#[sqlx::test(migrations = "../../db/migrations")]
async fn two_web_processes_can_open_only_one_session(pool: PgPool) -> TestResult {
    let directory = tempfile::tempdir()?;
    let registration = directory.path().join("registration.json");
    std::fs::write(&registration, serde_json::to_vec(&registration_json()?)?)?;
    let (mut first_web, first_address) = start_web(&registration, &pool).await?;
    let (mut second_web, second_address) = start_web(&registration, &pool).await?;
    assert_ne!(first_web.id(), second_web.id());
    assert_ne!(first_address, second_address);

    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()?;
    let response = client
        .get(format!(
            "http://{first_address}/lti/login?{}",
            form_data(&LOGIN)
        ))
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let login = LoginResponse::from_headers(response.headers())?;
    assert_eq!(login.url.host_str(), Some("moodle.example.test"));
    let state = login.field("state")?;
    let cookie = login.cookie_pair()?;
    let signed = token(&claims(login.field("nonce")?)?, Some(KID), &platform()?.key)?;
    let form = form_data(&[("state", state), ("id_token", &signed)]);
    let state_bytes = URL_SAFE_NO_PAD.decode(state)?;

    // Hold the challenge until both callbacks are blocked on it in PostgreSQL.
    let mut blocker = pool.begin().await?;
    sqlx::query!(
        "SELECT state FROM lti_launch_challenges WHERE state = $1 FOR UPDATE",
        state_bytes.as_slice()
    )
    .fetch_one(&mut *blocker)
    .await?;
    let release_challenge = async {
        wait_for_both_callbacks(&pool).await?;
        blocker.rollback().await?;
        Ok(())
    };
    let (first, second, ()) = tokio::try_join!(
        callback(&client, first_address, &form, cookie),
        callback(&client, second_address, &form, cookie),
        release_challenge,
    )?;
    let (accepted, rejected) = if first.status() == StatusCode::OK {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(accepted.status(), StatusCode::OK);
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    assert!(!rejected.headers().contains_key(SET_COOKIE));
    for address in [first_address, second_address] {
        let replay = callback(&client, address, &form, cookie).await?;
        assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
        assert!(!replay.headers().contains_key(SET_COOKIE));
    }

    let cookies = accepted.headers().get_all(SET_COOKIE);
    let session_secret = cookies
        .iter()
        .filter_map(|header| header.to_str().ok())
        .filter_map(|header| header.split_once(';'))
        .find_map(|(pair, _)| pair.strip_prefix("__Host-lti-session="))
        .ok_or("successful callback did not issue a session cookie")?;
    let session_secret = URL_SAFE_NO_PAD.decode(session_secret)?;
    let digest: [u8; 32] = Sha256::digest(&session_secret).into();
    let sessions = sqlx::query!(
        r#"
        SELECT launch_state, session_secret_digest, issuer, client_id, deployment_id,
               subject, resource_link_id, roles
        FROM lti_sessions
        "#,
    )
    .fetch_all(&pool)
    .await?;
    let [session] = sessions.as_slice() else {
        return Err(format!("expected one session, found {}", sessions.len()).into());
    };
    assert_eq!(session.launch_state, state_bytes);
    assert_eq!(session.session_secret_digest, digest);
    assert_eq!(session.issuer, ISSUER);
    assert_eq!(session.client_id, CLIENT);
    assert_eq!(session.deployment_id, DEPLOYMENT);
    assert_eq!(session.subject, SUBJECT);
    assert_eq!(session.resource_link_id, "private-synthetic-resource");
    assert_eq!(session.roles, [LEARNER]);

    let row = sqlx::query!(
        r#"SELECT count(*) AS "remaining!" FROM lti_launch_challenges WHERE state = $1"#,
        state_bytes.as_slice(),
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(row.remaining, 0);

    first_web.kill().await?;
    second_web.kill().await?;
    Ok(())
}
