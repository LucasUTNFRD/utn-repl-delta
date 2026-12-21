use repldelta_lti::Registration;
use serde::Deserialize;
use sqlx::PgPool;
use sqlx::types::Json;

use crate::SECRET_BYTES;

pub(super) struct Session {
    pub(super) resource_link_id: String,
    pub(super) subject: String,
    pub(super) roles: Vec<String>,
}

pub(super) struct PublicRevision {
    pub(super) title: String,
    pub(super) statement: String,
    pub(super) visible_cases: Json<Vec<VisibleCase>>,
}

#[derive(Debug, Deserialize)]
pub(super) struct VisibleCase {
    pub(super) input: String,
    pub(super) expected_output: String,
}

pub(super) struct Workspace {
    pub(super) revision: PublicRevision,
    pub(super) draft: Draft,
}

pub(super) struct Draft {
    pub(super) version: i64,
    pub(super) source: String,
}

pub(super) async fn session(
    pool: &PgPool,
    registration: &Registration,
    digest: &[u8; SECRET_BYTES],
) -> Result<Option<Session>, sqlx::Error> {
    let (issuer, client_id, deployment_id) = registration.registration_scope();
    sqlx::query_as!(
        Session,
        "SELECT resource_link_id, subject, roles FROM lti_sessions
         WHERE session_secret_digest = $1 AND issuer = $2 AND client_id = $3
           AND deployment_id = $4 AND expires_at > clock_timestamp()",
        digest.as_slice(),
        issuer,
        client_id,
        deployment_id,
    )
    .fetch_optional(pool)
    .await
}

pub(super) async fn approved_fixture(
    pool: &PgPool,
    revision_id: &str,
) -> Result<PublicRevision, sqlx::Error> {
    sqlx::query_as!(
        PublicRevision,
        r#"SELECT title, statement, visible_cases AS "visible_cases: Json<Vec<VisibleCase>>"
           FROM exercise_revisions WHERE revision_id = $1"#,
        revision_id,
    )
    .fetch_one(pool)
    .await
}

pub(super) async fn bound(
    pool: &PgPool,
    registration: &Registration,
    session: &Session,
) -> Result<bool, sqlx::Error> {
    let (issuer, client_id, deployment_id) = registration.registration_scope();
    sqlx::query_scalar!(
        "SELECT EXISTS (SELECT 1 FROM exercise_activities
          WHERE issuer = $1 AND client_id = $2 AND deployment_id = $3
            AND resource_link_id = $4) AS bound",
        issuer,
        client_id,
        deployment_id,
        session.resource_link_id,
    )
    .fetch_one(pool)
    .await
    .map(Option::unwrap_or_default)
}

pub(super) async fn publish(
    pool: &PgPool,
    registration: &Registration,
    session: &Session,
    revision_id: &str,
) -> Result<(), sqlx::Error> {
    let (issuer, client_id, deployment_id) = registration.registration_scope();
    sqlx::query!(
        "INSERT INTO exercise_activities
            (issuer, client_id, deployment_id, resource_link_id, revision_id, published_by)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (issuer, client_id, deployment_id, resource_link_id) DO NOTHING",
        issuer,
        client_id,
        deployment_id,
        session.resource_link_id,
        revision_id,
        session.subject,
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub(super) async fn workspace(
    pool: &PgPool,
    registration: &Registration,
    session: &Session,
) -> Result<Option<Workspace>, sqlx::Error> {
    let (issuer, client_id, deployment_id) = registration.registration_scope();
    let row = sqlx::query!(
        r#"SELECT r.title, r.statement, r.visible_cases AS "visible_cases: Json<Vec<VisibleCase>>",
                  COALESCE(d.source, r.starter_source) AS "source!",
                  COALESCE(d.version, 0) AS "version!"
           FROM exercise_activities a
           JOIN exercise_revisions r ON r.revision_id = a.revision_id
           LEFT JOIN exercise_drafts d ON d.activity_id = a.activity_id AND d.subject = $5
           WHERE a.issuer = $1 AND a.client_id = $2 AND a.deployment_id = $3
             AND a.resource_link_id = $4"#,
        issuer,
        client_id,
        deployment_id,
        session.resource_link_id,
        session.subject,
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|row| Workspace {
        revision: PublicRevision {
            title: row.title,
            statement: row.statement,
            visible_cases: row.visible_cases,
        },
        draft: Draft {
            version: row.version,
            source: row.source,
        },
    }))
}

pub(super) async fn save(
    pool: &PgPool,
    registration: &Registration,
    session: &Session,
    draft: &Draft,
) -> Result<Option<i64>, sqlx::Error> {
    let (issuer, client_id, deployment_id) = registration.registration_scope();
    // The scope is selected in the same statement as the write. The unique key
    // handles concurrent first saves and the version predicate handles subsequent saves.
    if draft.version == 0 {
        sqlx::query_scalar!(
            "INSERT INTO exercise_drafts (activity_id, subject, version, source)
             SELECT activity_id, $5, 1, $6 FROM exercise_activities
             WHERE issuer = $1 AND client_id = $2 AND deployment_id = $3
               AND resource_link_id = $4
             ON CONFLICT (activity_id, subject) DO NOTHING
             RETURNING version",
            issuer,
            client_id,
            deployment_id,
            session.resource_link_id,
            session.subject,
            draft.source,
        )
        .fetch_optional(pool)
        .await
    } else {
        sqlx::query_scalar!(
            "UPDATE exercise_drafts d SET version = d.version + 1, source = $7
             FROM exercise_activities a
             WHERE a.issuer = $1 AND a.client_id = $2 AND a.deployment_id = $3
               AND a.resource_link_id = $4
               AND d.activity_id = a.activity_id AND d.subject = $5 AND d.version = $6
               AND d.version < 9223372036854775807
             RETURNING d.version",
            issuer,
            client_id,
            deployment_id,
            session.resource_link_id,
            session.subject,
            draft.version,
            draft.source,
        )
        .fetch_optional(pool)
        .await
    }
}
