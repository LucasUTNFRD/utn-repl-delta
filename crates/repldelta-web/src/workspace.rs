use std::fmt::Write as _;
use std::sync::Arc;

use axum::extract::rejection::FormRejection;
use axum::extract::{DefaultBodyLimit, Form, State};
use axum::http::header::{
    ACCEPT, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ORIGIN, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac as _};
use serde::Deserialize;
use serde_json::json;
use sha2::Sha256;
use tower_http::compression::CompressionLayer;

use super::{App, SECRET_BYTES, browser_cookie, decode_secret, secret_digest};

mod store;

use store::{Draft, PublicRevision, Session};

const INSTRUCTOR: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#Instructor";
const LEARNER: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#Learner";
const APPROVED_FIXTURE: &str = "sum-two-integers-v1";
const MAX_SOURCE_BYTES: usize = 64 * 1024;
// URL encoding can take three bytes per source byte, and native forms use CRLF.
const MAX_FORM_BYTES: usize = 6 * MAX_SOURCE_BYTES + 1024;

const LEARNER_PAGE: &str = include_str!("../../../web/editor/learner.html");
const INSTRUCTOR_PAGE: &str = include_str!("../../../web/editor/instructor.html");
const PUBLICATION_READY: &str = include_str!("../../../web/editor/publication-ready.html");
const PUBLICATION_BOUND: &str = include_str!("../../../web/editor/publication-bound.html");
const CSS: &str = include_str!("../../../web/editor/workspace.css");
const WORKSPACE_JS: &str = include_str!("../../../web/editor/workspace.js");
const EDITOR_JS: &str = include_str!("../../../web/editor/dist/editor.js");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Learner,
    Instructor,
}

struct Access {
    secret: [u8; SECRET_BYTES],
    session: Session,
    role: Role,
}

enum Error {
    Invalid,
    Unauthenticated,
    Forbidden,
    Unbound,
    Unavailable,
}

impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        match self {
            Self::Invalid => (StatusCode::BAD_REQUEST, "Workspace request rejected."),
            Self::Unauthenticated => (
                StatusCode::UNAUTHORIZED,
                "Open this activity from Moodle to start a session.",
            ),
            Self::Forbidden => (StatusCode::FORBIDDEN, "Workspace access denied."),
            Self::Unbound => (
                StatusCode::FORBIDDEN,
                "The instructor has not published an exercise for this activity.",
            ),
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "Workspace temporarily unavailable.",
            ),
        }
        .into_response()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Publication {
    csrf: String,
    revision_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftForm {
    csrf: String,
    version: i64,
    source: String,
}

pub(super) fn routes() -> Router<Arc<App>> {
    let assets = Router::new()
        .route(
            "/assets/pr04/workspace.css",
            get(|| async { asset("text/css; charset=utf-8", CSS) }),
        )
        .route(
            "/assets/pr04/workspace.js",
            get(|| async { asset("text/javascript; charset=utf-8", WORKSPACE_JS) }),
        )
        .route(
            "/assets/pr04/editor.js",
            get(|| async { asset("text/javascript; charset=utf-8", EDITOR_JS) }),
        )
        .layer(CompressionLayer::new());
    Router::new()
        .route("/workspace", get(page))
        .route("/publish", post(publish))
        .route(
            "/draft",
            post(save).layer(DefaultBodyLimit::max(MAX_FORM_BYTES)),
        )
        .merge(assets)
}

fn asset(content_type: &'static str, body: &'static str) -> impl IntoResponse {
    (
        [
            (CONTENT_TYPE, content_type),
            (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
}

async fn access(app: &App, headers: &HeaderMap) -> Result<Access, Error> {
    let secret = browser_cookie(headers, "session").map_err(|_| Error::Unauthenticated)?;
    let session = store::session(&app.pool, &app.registration, &secret_digest(&secret))
        .await?
        .ok_or(Error::Unauthenticated)?;
    let role = match session.roles.as_slice() {
        [role] if role == LEARNER => Role::Learner,
        [role] if role == INSTRUCTOR => Role::Instructor,
        _ => return Err(Error::Forbidden),
    };
    Ok(Access {
        secret,
        session,
        role,
    })
}

fn csrf(secret: &[u8; SECRET_BYTES]) -> Result<Hmac<Sha256>, Error> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).map_err(|_| Error::Unavailable)?;
    mac.update(b"repldelta workspace form v1");
    Ok(mac)
}

fn authorize_write(
    app: &App,
    headers: &HeaderMap,
    access: &Access,
    role: Role,
    token: &str,
) -> Result<(), Error> {
    let mut origins = headers.get_all(ORIGIN).iter();
    if access.role != role
        || origins.next().and_then(|origin| origin.to_str().ok())
            != Some(app.registration.tool_origin())
        || origins.next().is_some()
    {
        return Err(Error::Forbidden);
    }

    let token = decode_secret(token).map_err(|_| Error::Forbidden)?;
    csrf(&access.secret)?
        .verify_slice(&token)
        .map_err(|_| Error::Forbidden)
}

async fn page(State(app): State<Arc<App>>, headers: HeaderMap) -> Result<Response, Error> {
    let access = access(&app, &headers).await?;
    match access.role {
        Role::Learner => {
            let workspace = store::workspace(&app.pool, &app.registration, &access.session)
                .await?
                .ok_or(Error::Unbound)?;
            learner_page(&access, &workspace.revision, &workspace.draft, "")
        }
        Role::Instructor => {
            let fixture = store::approved_fixture(&app.pool, APPROVED_FIXTURE).await?;
            let is_bound = store::bound(&app.pool, &app.registration, &access.session).await?;
            let publication = if is_bound {
                PUBLICATION_BOUND.to_owned()
            } else {
                render(
                    PUBLICATION_READY,
                    &[
                        ("csrf", &csrf_token(&access)?),
                        ("revision_id", APPROVED_FIXTURE),
                    ],
                )
            };
            Ok(html(render(
                INSTRUCTOR_PAGE,
                &[
                    ("title", &escape(&fixture.title)),
                    ("statement", &escape(&fixture.statement)),
                    ("publication", &publication),
                ],
            )))
        }
    }
}

async fn publish(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    form: Result<Form<Publication>, FormRejection>,
) -> Result<Redirect, Error> {
    let access = access(&app, &headers).await?;
    let Form(form) = form.map_err(|_| Error::Invalid)?;
    authorize_write(&app, &headers, &access, Role::Instructor, &form.csrf)?;
    if form.revision_id != APPROVED_FIXTURE {
        return Err(Error::Invalid);
    }
    store::publish(
        &app.pool,
        &app.registration,
        &access.session,
        APPROVED_FIXTURE,
    )
    .await?;
    Ok(Redirect::to("/workspace"))
}

async fn save(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    form: Result<Form<DraftForm>, FormRejection>,
) -> Result<Response, SaveError> {
    let access = access(&app, &headers).await?;
    let Form(form) = form
        .map_err(|error| {
            if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                error.into_response()
            } else {
                Error::Invalid.into_response()
            }
        })
        .map_err(SaveError::Response)?;
    authorize_write(&app, &headers, &access, Role::Learner, &form.csrf)?;
    let draft = Draft {
        version: form.version,
        source: form.source.replace("\r\n", "\n").replace('\r', "\n"),
    };
    if draft.version < 0 || draft.source.len() > MAX_SOURCE_BYTES || draft.source.contains('\0') {
        return Err(Error::Invalid.into());
    }
    if !store::bound(&app.pool, &app.registration, &access.session)
        .await
        .map_err(Error::from)?
    {
        return Err(Error::Unbound.into());
    }
    let json_requested = headers
        .get(ACCEPT)
        .is_some_and(|value| value == "application/json");
    let saved_version = store::save(&app.pool, &app.registration, &access.session, &draft)
        .await
        .map_err(Error::from)?;
    match saved_version {
        Some(version) if json_requested => {
            Ok(Json(json!({"version": version.to_string()})).into_response())
        }
        Some(_) => Ok(Redirect::to("/workspace").into_response()),
        None if json_requested => {
            Ok((StatusCode::CONFLICT, Json(json!({"error": "stale"}))).into_response())
        }
        None => {
            let workspace = store::workspace(&app.pool, &app.registration, &access.session)
                .await
                .map_err(Error::from)?
                .ok_or(Error::Unbound)?;
            let mut response = learner_page(
                &access,
                &workspace.revision,
                &draft,
                "This draft changed in another tab. Copy your edits before reopening the latest saved draft.",
            )?;
            *response.status_mut() = StatusCode::CONFLICT;
            Ok(response)
        }
    }
}

enum SaveError {
    Workspace(Error),
    Response(Response),
}

impl From<Error> for SaveError {
    fn from(error: Error) -> Self {
        Self::Workspace(error)
    }
}

impl IntoResponse for SaveError {
    fn into_response(self) -> Response {
        match self {
            Self::Workspace(error) => error.into_response(),
            Self::Response(response) => response,
        }
    }
}

fn csrf_token(access: &Access) -> Result<String, Error> {
    Ok(URL_SAFE_NO_PAD.encode(csrf(&access.secret)?.finalize().into_bytes()))
}

fn learner_page(
    access: &Access,
    revision: &PublicRevision,
    draft: &Draft,
    conflict: &str,
) -> Result<Response, Error> {
    let mut cases = String::new();
    for case in revision.visible_cases.iter() {
        let _ = write!(
            cases,
            "<dl><dt>Input</dt><dd><pre>{}</pre></dd><dt>Expected output</dt><dd><pre>{}</pre></dd></dl>",
            escape(&case.input),
            escape(&case.expected_output),
        );
    }
    Ok(html(render(
        LEARNER_PAGE,
        &[
            ("title", &escape(&revision.title)),
            ("statement", &escape(&revision.statement)),
            ("visible_cases", &cases),
            ("source", &escape(&draft.source)),
            ("csrf", &csrf_token(access)?),
            ("version", &draft.version.to_string()),
            ("conflict", &escape(conflict)),
        ],
    )))
}

fn html(body: String) -> Response {
    (
        [
            (REFERRER_POLICY, "same-origin"),
            (
                CONTENT_SECURITY_POLICY,
                "default-src 'self'; style-src 'self' 'unsafe-inline'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
            ),
            (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Html(body),
    )
        .into_response()
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn render(template: &str, values: &[(&str, &str)]) -> String {
    let mut rendered = String::with_capacity(template.len());
    let mut remainder = template;
    while let Some((literal, placeholder)) = remainder.split_once("{{") {
        rendered.push_str(literal);
        let Some((name, rest)) = placeholder.split_once("}}") else {
            rendered.push_str("{{");
            rendered.push_str(placeholder);
            return rendered;
        };
        if let Some((_, value)) = values.iter().find(|(key, _)| *key == name) {
            rendered.push_str(value);
        }
        remainder = rest;
    }
    rendered.push_str(remainder);
    rendered
}
