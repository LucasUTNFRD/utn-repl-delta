use axum::http::header::{ACCEPT, ACCEPT_ENCODING, CONTENT_ENCODING, ORIGIN};

use super::*;

const ORIGIN_VALUE: &str = "https://tool.example.test";
const FIXTURE: &str = "sum-two-integers-v1";
const STARTER: &str = "a, b = map(int, input().split())";
const OTHER_LINK: &str = "other-resource-link";

fn workspace_router(pool: PgPool) -> TestResult<Router> {
    let mut config = registration_json()?;
    config["allowed_roles"] = json!([LEARNER, INSTRUCTOR]);
    let registration =
        Registration::try_from(serde_json::from_value::<RegistrationConfig>(config)?)?;
    Ok(app(registration, pool))
}

async fn session(app: &Router, roles: &[&str], subject: &str, link: &str) -> TestResult<String> {
    let challenge = login(app, Method::GET).await?;
    let mut claims = claims(challenge.field("nonce")?)?;
    claims["sub"] = json!(subject);
    claims[ROLES_CLAIM] = json!(roles);
    claims[RESOURCE_CLAIM] = json!({"id": link});
    let token = token(&claims, Some(KID), &platform()?.key)?;
    let response = callback(
        app.clone(),
        challenge.field("state")?,
        &token,
        Some(challenge.cookie_pair()?),
    )
    .await?;
    assert_eq!(response.status(), StatusCode::OK);
    for header in response.headers().get_all(SET_COOKIE) {
        let value = header.to_str()?;
        if value.starts_with("__Host-lti-session=") {
            return Ok(value
                .split_once(';')
                .ok_or("malformed session cookie")?
                .0
                .to_owned());
        }
    }
    Err("missing session cookie".into())
}

async fn get(app: &Router, cookie: &str, path: &str) -> TestResult<Response> {
    let request = Request::get(path)
        .header(COOKIE, cookie)
        .header(ACCEPT_ENCODING, "gzip")
        .body(Body::empty())?;
    Ok(app.clone().oneshot(request).await?)
}

async fn text(response: Response) -> TestResult<String> {
    Ok(String::from_utf8(
        to_bytes(response.into_body(), 1024 * 1024).await?.to_vec(),
    )?)
}

async fn page(app: &Router, cookie: &str) -> TestResult<String> {
    let response = get(app, cookie, "/workspace").await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!response.headers().contains_key(CONTENT_ENCODING));
    assert_eq!(response.headers()[REFERRER_POLICY], "same-origin");
    let page = text(response).await?;
    for sentinel in ["71432569", "-81600437", "-10167868"] {
        assert!(!page.contains(sentinel));
    }
    Ok(page)
}

fn field<'a>(page: &'a str, name: &str) -> TestResult<&'a str> {
    let (_, value) = page
        .split_once(&format!("name=\"{name}\" value=\""))
        .ok_or("missing form input")?;
    Ok(value.split_once('"').ok_or("malformed form input")?.0)
}

async fn submit(
    app: &Router,
    path: &str,
    cookie: &str,
    origins: &[&str],
    fields: &[(&str, &str)],
    json: bool,
) -> TestResult<Response> {
    let mut request = Request::post(path)
        .header(COOKIE, cookie)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded");
    for origin in origins {
        request = request.header(ORIGIN, *origin);
    }
    if json {
        request = request.header(ACCEPT, "application/json");
    }
    Ok(app
        .clone()
        .oneshot(request.body(Body::from(form_data(fields)))?)
        .await?)
}

async fn publish(app: &Router, cookie: &str) -> TestResult {
    let prepared = page(app, cookie).await?;
    let form = &[
        ("csrf", field(&prepared, "csrf")?),
        ("revision_id", FIXTURE),
    ];
    for _ in 0..2 {
        let response = submit(app, "/publish", cookie, &[ORIGIN_VALUE], form, false).await?;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()[LOCATION], "/workspace");
    }
    assert!(!page(app, cookie).await?.contains("action=\"/publish\""));
    Ok(())
}

async fn save(
    app: &Router,
    cookie: &str,
    csrf: &str,
    version: &str,
    source: &str,
    json: bool,
) -> TestResult<Response> {
    submit(
        app,
        "/draft",
        cookie,
        &[ORIGIN_VALUE],
        &[("csrf", csrf), ("version", version), ("source", source)],
        json,
    )
    .await
}

#[sqlx::test(migrations = "../../db/migrations")]
async fn requires_live_scoped_session_exact_role_and_origin(pool: PgPool) -> TestResult {
    let app = workspace_router(pool.clone())?;
    let learner = session(&app, &[LEARNER], SUBJECT, RESOURCE_LINK_ID).await?;
    let instructor = session(&app, &[INSTRUCTOR], SUBJECT, RESOURCE_LINK_ID).await?;
    let mixed = session(&app, &[LEARNER, INSTRUCTOR], SUBJECT, RESOURCE_LINK_ID).await?;
    assert_eq!(
        get(&app, "invalid", "/workspace").await?.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        get(&app, &mixed, "/workspace").await?.status(),
        StatusCode::FORBIDDEN
    );
    let unbound = get(&app, &learner, "/workspace").await?;
    assert_eq!(unbound.status(), StatusCode::FORBIDDEN);
    assert!(!text(unbound).await?.contains("Sum two integers"));
    let prepared = page(&app, &instructor).await?;
    let csrf = field(&prepared, "csrf")?;
    let form = &[("csrf", csrf), ("revision_id", FIXTURE)];
    for origins in [
        &[][..],
        &["null"][..],
        &["https://other.example.test"][..],
        &[ORIGIN_VALUE, ORIGIN_VALUE][..],
    ] {
        assert_eq!(
            submit(&app, "/publish", &instructor, origins, form, false)
                .await?
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        submit(&app, "/publish", &learner, &[ORIGIN_VALUE], form, false)
            .await?
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        save(&app, &instructor, csrf, "0", "private", true)
            .await?
            .status(),
        StatusCode::FORBIDDEN
    );
    let unknown = &[("csrf", csrf), ("revision_id", "unreviewed")];
    assert_eq!(
        submit(
            &app,
            "/publish",
            &instructor,
            &[ORIGIN_VALUE],
            unknown,
            false
        )
        .await?
        .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        get(&app, &learner, "/workspace").await?.status(),
        StatusCode::FORBIDDEN
    );
    publish(&app, &instructor).await?;
    sqlx::query("UPDATE lti_sessions SET deployment_id = 'foreign' WHERE roles = ARRAY[$1]")
        .bind(LEARNER)
        .execute(&pool)
        .await?;
    assert_eq!(
        get(&app, &learner, "/workspace").await?.status(),
        StatusCode::UNAUTHORIZED
    );
    sqlx::query("UPDATE lti_sessions SET expires_at = clock_timestamp()")
        .execute(&pool)
        .await?;
    assert_eq!(
        get(&app, &instructor, "/workspace").await?.status(),
        StatusCode::UNAUTHORIZED
    );
    let asset = get(&app, "", "/assets/pr04/editor.js").await?;
    assert_eq!(asset.status(), StatusCode::OK);
    assert_eq!(asset.headers()[CONTENT_ENCODING], "gzip");
    assert!(to_bytes(asset.into_body(), 250 * 1024).await?.len() < 250 * 1024);
    Ok(())
}

#[sqlx::test(migrations = "../../db/migrations")]
async fn draft_scopes_recovery_and_preserves_stale_native_buffer(pool: PgPool) -> TestResult {
    let app = workspace_router(pool.clone())?;
    let instructor = session(&app, &[INSTRUCTOR], SUBJECT, RESOURCE_LINK_ID).await?;
    publish(&app, &instructor).await?;
    let learner = session(&app, &[LEARNER], SUBJECT, RESOURCE_LINK_ID).await?;
    let initial = page(&app, &learner).await?;
    assert!(initial.contains(STARTER));
    assert!(initial.contains("<pre>2 3\n</pre>"));
    assert_eq!(field(&initial, "version")?, "0");
    let csrf = field(&initial, "csrf")?;
    let source = "\r\nprint(\"¡hola!\")\r\n</textarea><script>{{csrf}}</script> &\r\n";
    assert_eq!(
        save(&app, &learner, csrf, "0", source, false)
            .await?
            .status(),
        StatusCode::SEE_OTHER
    );

    let restarted = workspace_router(pool)?;
    let relaunched = session(&restarted, &[LEARNER], SUBJECT, RESOURCE_LINK_ID).await?;
    let recovered = page(&restarted, &relaunched).await?;
    assert_eq!(field(&recovered, "version")?, "1");
    assert!(recovered.contains(">\n\nprint(&quot;¡hola!&quot;)\n"));
    assert!(recovered.contains("&lt;/textarea&gt;&lt;script&gt;{{csrf}}&lt;/script&gt; &amp;\n"));
    assert_eq!(
        save(&app, &relaunched, csrf, "1", "old tab source", true)
            .await?
            .status(),
        StatusCode::FORBIDDEN
    );

    let second = session(&app, &[LEARNER], "second-learner", RESOURCE_LINK_ID).await?;
    let copied = session(&app, &[LEARNER], SUBJECT, OTHER_LINK).await?;
    assert_eq!(
        get(&app, &copied, "/workspace").await?.status(),
        StatusCode::FORBIDDEN
    );
    publish(
        &app,
        &session(&app, &[INSTRUCTOR], SUBJECT, OTHER_LINK).await?,
    )
    .await?;
    for cookie in [&second, &copied] {
        let other = page(&app, cookie).await?;
        assert_eq!(field(&other, "version")?, "0");
        assert!(other.contains(STARTER));
        assert!(!other.contains("¡hola!"));
        let injected = &[
            ("csrf", field(&other, "csrf")?),
            ("version", "0"),
            ("source", ""),
            ("subject", SUBJECT),
        ];
        assert_eq!(
            submit(&app, "/draft", cookie, &[ORIGIN_VALUE], injected, true)
                .await?
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    assert!(!page(&app, &instructor).await?.contains("¡hola!"));
    let stale = save(
        &app,
        &relaunched,
        field(&recovered, "csrf")?,
        "0",
        "\nlocal <edit>\n",
        false,
    )
    .await?;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let stale = text(stale).await?;
    assert!(stale.contains(">\n\nlocal &lt;edit&gt;\n</textarea>"));
    assert!(stale.contains("Copy your edits before reopening"));
    assert_eq!(field(&page(&app, &learner).await?, "version")?, "1");
    Ok(())
}

#[sqlx::test(migrations = "../../db/migrations")]
async fn concurrent_first_and_later_saves_require_one_winner(pool: PgPool) -> TestResult {
    let app = workspace_router(pool.clone())?;
    let instructor = session(&app, &[INSTRUCTOR], SUBJECT, RESOURCE_LINK_ID).await?;
    publish(&app, &instructor).await?;
    let learner = session(&app, &[LEARNER], SUBJECT, RESOURCE_LINK_ID).await?;
    let initial = page(&app, &learner).await?;
    let csrf = field(&initial, "csrf")?;
    for version in 0..=1 {
        let mut gate = pool.begin().await?;
        sqlx::query("LOCK TABLE exercise_drafts IN SHARE MODE")
            .execute(&mut *gate)
            .await?;
        let expected = version.to_string();
        let wait =
            async {
                tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        let count = sqlx::query_scalar::<_, i64>(
                        "SELECT count(*) FROM pg_locks WHERE relation = 'exercise_drafts'::regclass
                         AND mode = 'RowExclusiveLock' AND NOT granted",
                    ).fetch_one(&mut *gate).await?;
                        if count == 2 {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                    Ok::<_, sqlx::Error>(())
                })
                .await??;
                gate.commit().await?;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
            };
        let (first, second, released) = tokio::join!(
            save(&app, &learner, csrf, &expected, "first source", true),
            save(&app, &learner, csrf, &expected, "second source", true),
            wait,
        );
        released?;
        let first = first?;
        let second = second?;
        let (winner, committed, stale) = match (first.status(), second.status()) {
            (StatusCode::OK, StatusCode::CONFLICT) => ("first source", first, second),
            (StatusCode::CONFLICT, StatusCode::OK) => ("second source", second, first),
            statuses => {
                return Err(
                    format!("expected exactly one successful save, got {statuses:?}").into(),
                );
            }
        };
        let version = (version + 1).to_string();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text(committed).await?)?,
            json!({"version": version})
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text(stale).await?)?,
            json!({"error": "stale"})
        );
        let current = page(&app, &learner).await?;
        assert!(current.contains(winner));
        assert_eq!(field(&current, "version")?, version);
    }
    Ok(())
}
