use std::io;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, Form, Query, State};
use axum::http::header::{CACHE_CONTROL, COOKIE, LOCATION, REFERRER_POLICY, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Router, middleware};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use repldelta_lti::{LoginRequest, Registration, RegistrationConfig};
use serde::Deserialize;
use sqlx::PgPool;

mod storage;
mod workspace;

#[cfg(test)]
mod ags_store;

use storage::{challenge_nonce, insert_challenge, open_session, secret_digest};

const CHALLENGE_LIFETIME: Duration = Duration::from_secs(300);
const SESSION_LIFETIME: Duration = Duration::from_secs(3600);
const SECRET_BYTES: usize = 32;
const DEFAULT_PORT: u16 = 8080;
const LAUNCH_COOKIE_ATTRIBUTES: &str = "Path=/; Secure; HttpOnly; SameSite=None";

struct App {
    registration: Registration,
    pool: PgPool,
}

#[derive(Deserialize)]
struct LaunchRequest {
    state: String,
    id_token: String,
}

enum RequestError {
    Rejected,
    Unavailable,
}

impl IntoResponse for RequestError {
    fn into_response(self) -> Response {
        match self {
            Self::Rejected => (StatusCode::BAD_REQUEST, "LTI request rejected.").into_response(),
            Self::Unavailable => {
                (StatusCode::SERVICE_UNAVAILABLE, "LTI launch unavailable.").into_response()
            }
        }
    }
}

fn app(registration: Registration, pool: PgPool) -> Router {
    Router::new()
        .route("/lti/login", get(login_get).post(login_post))
        .route("/lti/launch", post(launch))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .merge(workspace::routes())
        .layer(middleware::map_response(
            |mut response: Response| async move {
                response
                    .headers_mut()
                    .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
                response
                    .headers_mut()
                    .entry(REFERRER_POLICY)
                    .or_insert(HeaderValue::from_static("no-referrer"));
                response
            },
        ))
        .with_state(Arc::new(App { registration, pool }))
}

async fn login_get(
    State(app): State<Arc<App>>,
    query: Result<Query<LoginRequest>, QueryRejection>,
) -> Result<Response, RequestError> {
    begin_login(&app, query.map_err(|_| RequestError::Rejected)?.0).await
}

async fn login_post(
    State(app): State<Arc<App>>,
    form: Result<Form<LoginRequest>, FormRejection>,
) -> Result<Response, RequestError> {
    begin_login(&app, form.map_err(|_| RequestError::Rejected)?.0).await
}

async fn begin_login(app: &App, request: LoginRequest) -> Result<Response, RequestError> {
    let login = app
        .registration
        .begin_login(request)
        .map_err(|_| RequestError::Rejected)?;
    let state = random_bytes()?;
    let encoded_state = URL_SAFE_NO_PAD.encode(state);
    let nonce = URL_SAFE_NO_PAD.encode(random_bytes()?);
    let browser_secret = random_bytes()?;
    let location = HeaderValue::from_str(login.authorization_url(&encoded_state, &nonce).as_str())
        .map_err(|_| RequestError::Unavailable)?;
    let cookie = launch_cookie(
        &encoded_state,
        &URL_SAFE_NO_PAD.encode(browser_secret),
        CHALLENGE_LIFETIME.as_secs(),
    )?;

    let inserted = insert_challenge(
        &app.pool,
        &app.registration,
        &state,
        &nonce,
        &secret_digest(&browser_secret),
    )
    .await
    .map_err(|_| RequestError::Unavailable)?;
    if !inserted {
        return Err(RequestError::Unavailable);
    }

    Ok((
        StatusCode::SEE_OTHER,
        [(LOCATION, location), (SET_COOKIE, cookie)],
    )
        .into_response())
}

async fn launch(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    form: Result<Form<LaunchRequest>, FormRejection>,
) -> Result<Response, RequestError> {
    finish_launch(&app, &headers, form.map_err(|_| RequestError::Rejected)?.0).await
}

async fn finish_launch(
    app: &App,
    headers: &HeaderMap,
    request: LaunchRequest,
) -> Result<Response, RequestError> {
    let state = decode_secret(&request.state)?;
    let browser_secret = browser_cookie(headers, &request.state)?;
    let browser_digest = secret_digest(&browser_secret);
    let nonce = challenge_nonce(&app.pool, &app.registration, &state, &browser_digest)
        .await
        .map_err(|_| RequestError::Unavailable)?
        .ok_or(RequestError::Rejected)?;

    let verified = app
        .registration
        .verify_launch(&request.id_token, &nonce)
        .map_err(|_| RequestError::Rejected)?;
    let cookie = launch_cookie(&request.state, "", 0)?;
    let session_secret = random_bytes()?;
    let session = session_cookie(&session_secret)?;
    let opened = open_session(
        &app.pool,
        &app.registration,
        &state,
        &nonce,
        &browser_digest,
        &secret_digest(&session_secret),
        &verified,
    )
    .await
    .map_err(|_| RequestError::Unavailable)?;
    if !opened {
        return Err(RequestError::Rejected);
    }

    let mut response = Html(include_str!("launch.html")).into_response();
    response.headers_mut().append(SET_COOKIE, cookie);
    response.headers_mut().append(SET_COOKIE, session);
    Ok(response)
}

fn random_bytes() -> Result<[u8; SECRET_BYTES], RequestError> {
    let mut bytes = [0; SECRET_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| RequestError::Unavailable)?;
    Ok(bytes)
}

fn decode_secret(value: &str) -> Result<[u8; SECRET_BYTES], RequestError> {
    if value.len() != 43 {
        return Err(RequestError::Rejected);
    }
    let mut bytes = [0; SECRET_BYTES];
    let decoded = URL_SAFE_NO_PAD
        .decode_slice(value, &mut bytes)
        .map_err(|_| RequestError::Rejected)?;
    if decoded != SECRET_BYTES {
        return Err(RequestError::Rejected);
    }
    Ok(bytes)
}

fn launch_cookie(state: &str, secret: &str, max_age: u64) -> Result<HeaderValue, RequestError> {
    cookie_header(&format!(
        "__Host-lti-{state}={secret}; {LAUNCH_COOKIE_ATTRIBUTES}; Max-Age={max_age}"
    ))
}

fn session_cookie(secret: &[u8; SECRET_BYTES]) -> Result<HeaderValue, RequestError> {
    cookie_header(&format!(
        "__Host-lti-session={}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={}",
        URL_SAFE_NO_PAD.encode(secret),
        SESSION_LIFETIME.as_secs(),
    ))
}

fn cookie_header(value: &str) -> Result<HeaderValue, RequestError> {
    let mut header = HeaderValue::from_str(value).map_err(|_| RequestError::Unavailable)?;
    header.set_sensitive(true);
    Ok(header)
}

fn browser_cookie(headers: &HeaderMap, state: &str) -> Result<[u8; SECRET_BYTES], RequestError> {
    let name = format!("__Host-lti-{state}");
    let mut matching_value = None;
    for header in headers.get_all(COOKIE) {
        let header = header.to_str().map_err(|_| RequestError::Rejected)?;
        for pair in header.split(';') {
            if let Some((key, value)) = pair.trim().split_once('=')
                && key == name
                && matching_value.replace(value).is_some()
            {
                return Err(RequestError::Rejected);
            }
        }
    }
    decode_secret(matching_value.ok_or(RequestError::Rejected)?)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (path, port) = arguments()?;
    let json = std::fs::read(path)?;
    let config: RegistrationConfig = serde_json::from_slice(&json)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid registration JSON"))?;
    let registration = Registration::try_from(config)?;
    let database_url = std::env::var("DATABASE_URL")
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "DATABASE_URL is required"))?;
    let pool = PgPool::connect(&database_url).await?;
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    eprintln!("REPL-Delta listening on {}", listener.local_addr()?);
    axum::serve(listener, app(registration, pool)).await?;
    Ok(())
}

fn arguments() -> Result<(PathBuf, u16), io::Error> {
    fn usage() -> io::Error {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: repldelta-web <registration.json> [port]",
        )
    }

    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or_else(usage)?.into();
    let port = args
        .next()
        .map(|value| {
            value
                .to_str()
                .and_then(|text| text.parse().ok())
                .ok_or_else(usage)
        })
        .transpose()?
        .unwrap_or(DEFAULT_PORT);
    if args.next().is_some() {
        return Err(usage());
    }
    Ok((path, port))
}

#[cfg(test)]
mod tests;
