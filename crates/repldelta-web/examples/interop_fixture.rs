use std::collections::HashMap;
use std::error::Error;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Form, Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use sqlx::PgPool;

const SAMPLE_BYTES: usize = 10 * 1024;

async fn plain_login(
    Query(query): Query<HashMap<String, String>>,
) -> Result<impl IntoResponse, StatusCode> {
    let id = query
        .get("login_hint")
        .filter(|id| id.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        .ok_or(StatusCode::BAD_REQUEST)?;
    Ok((
        StatusCode::SEE_OTHER,
        [
            (
                header::LOCATION,
                format!("https://moodle.example.test/auth?state={id}&nonce={id}"),
            ),
            (
                header::SET_COOKIE,
                format!("__Host-lti-{id}=control; Path=/; Secure; HttpOnly; SameSite=None"),
            ),
        ],
    ))
}

async fn plain_launch(
    Form(form): Form<HashMap<String, String>>,
) -> Result<impl IntoResponse, StatusCode> {
    if !form.contains_key("state") || !form.contains_key("id_token") {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok((
        [(
            header::SET_COOKIE,
            "__Host-lti-session=control; Path=/; Secure; HttpOnly; SameSite=Lax",
        )],
        "LTI launch accepted.",
    ))
}

async fn plain_write(body: Bytes) -> StatusCode {
    if body.len() == SAMPLE_BYTES {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::BAD_REQUEST
    }
}

async fn sample_write(
    State(pool): State<PgPool>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<StatusCode, StatusCode> {
    if body.len() != SAMPLE_BYTES {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut transaction = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    sqlx::query("INSERT INTO interop_samples (id, payload) VALUES ($1, $2)")
        .bind(id)
        .bind(body.as_ref())
        .execute(&mut *transaction)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    transaction
        .commit()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(StatusCode::NO_CONTENT)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let port: u16 = std::env::args()
        .nth(1)
        .ok_or("usage: interop_fixture PORT")?
        .parse()?;
    let pool = PgPool::connect(&std::env::var("DATABASE_URL")?).await?;
    let app = Router::new()
        .route("/lti/login", get(plain_login))
        .route("/lti/launch", post(plain_launch))
        .route("/plain/{id}", post(plain_write))
        .route("/sample/{id}", post(sample_write))
        .with_state(pool);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
