use repldelta_lti::ags::{AgsGrant, RESULT_SCOPE, SCORE_SCOPE};
use repldelta_lti::{Registration, VerifiedLaunch};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use subtle::ConstantTimeEq as _;

use super::{CHALLENGE_LIFETIME, SECRET_BYTES, SESSION_LIFETIME};

const MAX_CHALLENGES: i64 = 1024;
// Serializes challenge admission across processes so purge/count/insert cannot race.
const CHALLENGE_CAPACITY_LOCK: i64 = 0x5244_4c54_4943_4150;

pub(super) fn secret_digest(secret: &[u8; SECRET_BYTES]) -> [u8; SECRET_BYTES] {
    Sha256::digest(secret).into()
}

pub(super) async fn insert_challenge(
    pool: &PgPool,
    registration: &Registration,
    state: &[u8; SECRET_BYTES],
    nonce: &str,
    browser_digest: &[u8; SECRET_BYTES],
) -> Result<bool, sqlx::Error> {
    let (issuer, client_id, deployment_id) = registration.registration_scope();
    // The capacity count must see inserts committed while waiting for the advisory lock.
    let mut transaction = pool
        .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
        .await?;
    let _ = sqlx::query_scalar!(
        "SELECT pg_advisory_xact_lock($1) IS NULL AS locked",
        CHALLENGE_CAPACITY_LOCK,
    )
    .fetch_one(&mut *transaction)
    .await?;
    sqlx::query!("DELETE FROM lti_launch_challenges WHERE expires_at <= statement_timestamp()")
        .execute(&mut *transaction)
        .await?;
    sqlx::query!("DELETE FROM lti_sessions WHERE expires_at <= statement_timestamp()")
        .execute(&mut *transaction)
        .await?;
    let inserted = sqlx::query!(
        "INSERT INTO lti_launch_challenges
            (state, nonce, browser_secret_digest, issuer, client_id, deployment_id,
             target_link_uri, expires_at)
         SELECT $1, $2, $3, $4, $5, $6, $7,
                clock_timestamp() + make_interval(secs => $8)
         WHERE (SELECT count(*) FROM lti_launch_challenges
                WHERE expires_at > statement_timestamp()) < $9",
        state.as_slice(),
        nonce,
        browser_digest.as_slice(),
        issuer,
        client_id,
        deployment_id,
        registration.target_link_uri(),
        CHALLENGE_LIFETIME.as_secs_f64(),
        MAX_CHALLENGES,
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(inserted.rows_affected() == 1)
}

pub(super) async fn challenge_nonce(
    pool: &PgPool,
    registration: &Registration,
    state: &[u8; SECRET_BYTES],
    browser_digest: &[u8; SECRET_BYTES],
) -> Result<Option<String>, sqlx::Error> {
    let (issuer, client_id, deployment_id) = registration.registration_scope();
    let challenge = sqlx::query!(
        "SELECT nonce, browser_secret_digest FROM lti_launch_challenges
         WHERE state = $1 AND issuer = $2 AND client_id = $3 AND deployment_id = $4
           AND target_link_uri = $5 AND expires_at > clock_timestamp()",
        state.as_slice(),
        issuer,
        client_id,
        deployment_id,
        registration.target_link_uri(),
    )
    .fetch_optional(pool)
    .await?;
    Ok(challenge
        .filter(|row| bool::from(row.browser_secret_digest.ct_eq(browser_digest)))
        .map(|row| row.nonce))
}

pub(super) async fn open_session(
    pool: &PgPool,
    registration: &Registration,
    state: &[u8; SECRET_BYTES],
    nonce: &str,
    browser_digest: &[u8; SECRET_BYTES],
    session_digest: &[u8; SECRET_BYTES],
    launch: &VerifiedLaunch,
) -> Result<bool, sqlx::Error> {
    let (issuer, client_id, deployment_id) = launch.registration_scope();
    let ags_grant = registration.ags_grant(launch);
    let ags_lineitem = ags_grant.as_ref().map(AgsGrant::line_item);
    let ags_scopes: Vec<_> = ags_grant
        .iter()
        .flat_map(AgsGrant::scopes)
        .filter(|scope| matches!(scope.as_str(), SCORE_SCOPE | RESULT_SCOPE))
        .cloned()
        .collect();
    let mut transaction = pool
        .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
        .await?;
    // Check expiry after obtaining the row lock, including after another holder rolls back.
    let challenge = sqlx::query_scalar!(
        "SELECT state FROM lti_launch_challenges WHERE state = $1 FOR UPDATE",
        state.as_slice(),
    )
    .fetch_optional(&mut *transaction)
    .await?;
    if challenge.is_none() {
        transaction.rollback().await?;
        return Ok(false);
    }
    // Only the statement that consumed the live challenge can insert a session.
    let inserted = sqlx::query!(
        "WITH consumed AS (
             DELETE FROM lti_launch_challenges
             WHERE state = $1 AND nonce = $2 AND browser_secret_digest = $3
               AND issuer = $4 AND client_id = $5 AND deployment_id = $6
               AND target_link_uri = $7 AND expires_at > clock_timestamp()
             RETURNING state, issuer, client_id, deployment_id
         )
         INSERT INTO lti_sessions
            (session_secret_digest, launch_state, issuer, client_id, deployment_id,
             subject, resource_link_id, roles, expires_at, ags_lineitem, ags_scopes)
         SELECT $8, state, issuer, client_id, deployment_id, $9, $10, $11,
                clock_timestamp() + make_interval(secs => $12), $13, $14
         FROM consumed",
        state.as_slice(),
        nonce,
        browser_digest.as_slice(),
        issuer,
        client_id,
        deployment_id,
        registration.target_link_uri(),
        session_digest.as_slice(),
        launch.subject(),
        launch.resource_link_id(),
        launch.allowed_roles(),
        SESSION_LIFETIME.as_secs_f64(),
        ags_lineitem,
        &ags_scopes,
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(inserted.rows_affected() == 1)
}
