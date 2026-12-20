use std::error::Error;
use std::io;
use std::time::Duration;

use repldelta_lti::ags::{ActivityProgress, AgsClient, AgsGrant, RESULT_SCOPE, SCORE_SCOPE};
use time::OffsetDateTime;

pub(super) async fn send(
    client: &AgsClient<'_>,
    grant: &AgsGrant<'_>,
    read_results: bool,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    if !grant.scopes().iter().any(|scope| scope == SCORE_SCOPE) {
        return Err(io::Error::other("the selected launch does not grant score access").into());
    }
    if read_results && !grant.scopes().iter().any(|scope| scope == RESULT_SCOPE) {
        return Err(io::Error::other("the selected launch does not grant result access").into());
    }

    let first = OffsetDateTime::now_utc().replace_nanosecond(0)?;
    client
        .post_score_for_grant(grant, 40.0, 100.0, first, ActivityProgress::Completed)
        .await?;
    println!("Moodle accepted the synthetic score of 40.");
    tokio::time::sleep(Duration::from_secs(1)).await;
    let second = OffsetDateTime::now_utc().replace_nanosecond(0)?;
    if second <= first {
        return Err(io::Error::other("the clock did not advance after the first score").into());
    }
    client
        .post_score_for_grant(grant, 95.0, 100.0, second, ActivityProgress::Completed)
        .await?;
    println!("Moodle accepted the synthetic score of 95.");

    if read_results {
        let result = client
            .get_result_for_grant(grant)
            .await?
            .ok_or_else(|| io::Error::other("Moodle reported no score"))?;
        let percent = result.score / result.score_maximum * 100.0;
        if !percent.is_finite() || (percent - 95.0).abs() > 1e-6 {
            return Err(io::Error::other("Moodle reported a result other than 95%").into());
        }
        println!("Moodle reported 95% for the synthetic learner.");
    }
    Ok(())
}
