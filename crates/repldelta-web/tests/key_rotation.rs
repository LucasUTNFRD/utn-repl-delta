use repldelta_lti::{Registration, RegistrationConfig};
use serde_json::{Value, json};

#[allow(dead_code)]
mod support;
use support::{KID, Platform, SUBJECT, TestResult, claims, platform, registration_json, token};

fn registration(keys: &[&Value]) -> TestResult<Registration> {
    let mut config = registration_json()?;
    config["jwks"] = json!({ "keys": keys });
    let config: RegistrationConfig = serde_json::from_value(config)?;
    Ok(Registration::try_from(config)?)
}

#[test]
fn manual_platform_rotation_requires_a_matching_registered_key() -> TestResult {
    const NEW_KID: &str = "synthetic-rotated-key";
    const NONCE: &str = "synthetic-rotation-nonce";

    let old = platform()?;
    let new = Platform::generate(NEW_KID)?;
    let claims = claims(NONCE)?;
    let old_launch = token(&claims, Some(KID), &old.key)?;
    let new_launch = token(&claims, Some(NEW_KID), &new.key)?;

    let before = registration(&[&old.jwk])?;
    assert_eq!(before.verify_launch(&old_launch, NONCE)?.subject(), SUBJECT);
    assert!(before.verify_launch(&new_launch, NONCE).is_err());

    let overlap = registration(&[&old.jwk, &new.jwk])?;
    assert!(overlap.verify_launch(&old_launch, NONCE).is_ok());
    assert!(overlap.verify_launch(&new_launch, NONCE).is_ok());
    let unknown_kid = token(&claims, Some("unregistered-key"), &new.key)?;
    assert!(overlap.verify_launch(&unknown_kid, NONCE).is_err());
    let new_signature_with_old_kid = token(&claims, Some(KID), &new.key)?;
    assert!(
        overlap
            .verify_launch(&new_signature_with_old_kid, NONCE)
            .is_err()
    );
    let old_signature_with_new_kid = token(&claims, Some(NEW_KID), &old.key)?;
    assert!(
        overlap
            .verify_launch(&old_signature_with_new_kid, NONCE)
            .is_err()
    );

    let after = registration(&[&new.jwk])?;
    assert!(after.verify_launch(&old_launch, NONCE).is_err());
    assert_eq!(after.verify_launch(&new_launch, NONCE)?.subject(), SUBJECT);
    Ok(())
}
