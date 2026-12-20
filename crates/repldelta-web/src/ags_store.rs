use std::io;

use repldelta_lti::Registration;
use sqlx::PgPool;

pub(super) struct StoredGrant {
    pub(super) lineitem: String,
    pub(super) scopes: Vec<String>,
}

pub(super) async fn select_grant(
    pool: &PgPool,
    registration: &Registration,
    subject: &str,
    resource_link_id: &str,
) -> io::Result<StoredGrant> {
    let (issuer, client_id, deployment_id) = registration.registration_scope();
    let grants = sqlx::query!(
        r#"SELECT ags_lineitem AS "lineitem!", ags_scopes
           FROM lti_sessions
           WHERE issuer = $1 AND client_id = $2 AND deployment_id = $3
             AND subject = $4 AND resource_link_id = $5
             AND roles @> ARRAY['http://purl.imsglobal.org/vocab/lis/v2/membership#Learner']
             AND expires_at > statement_timestamp() AND ags_lineitem IS NOT NULL
           LIMIT 2"#,
        issuer,
        client_id,
        deployment_id,
        subject,
        resource_link_id,
    )
    .fetch_all(pool)
    .await
    .map_err(|_| io::Error::other("unable to query synthetic launch grants"))?;

    match grants.as_slice() {
        [grant] => Ok(StoredGrant {
            lineitem: grant.lineitem.clone(),
            scopes: grant.ags_scopes.clone(),
        }),
        [] => Err(io::Error::other(
            "no live AGS grant for the expected launch",
        )),
        _ => Err(io::Error::other(
            "multiple live AGS grants for the expected launch",
        )),
    }
}
