//! OAuth client authentication and single-line-item Assignment and Grade Services.

use std::time::Duration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderValue};
use reqwest::{Certificate, Client, Response, StatusCode};
use rsa::RsaPrivateKey;
use rsa::pkcs1::{DecodeRsaPrivateKey, EncodeRsaPrivateKey};
use rsa::pkcs8::DecodePrivateKey;
use rsa::traits::PublicKeyParts as _;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use thiserror::Error;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use url::{Origin, Url};

use super::{InvalidRegistration, Registration, VerifiedLaunch, https_url};

/// OAuth scope for publishing scores.
pub const SCORE_SCOPE: &str = "https://purl.imsglobal.org/spec/lti-ags/scope/score";
/// OAuth scope for reading results.
pub const RESULT_SCOPE: &str = "https://purl.imsglobal.org/spec/lti-ags/scope/result.readonly";
const SCORE_MEDIA_TYPE: &str = "application/vnd.ims.lis.v1.score+json";
const RESULT_MEDIA_TYPE: &str = "application/vnd.ims.lis.v2.resultcontainer+json";
const LEARNER: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#Learner";
const JWT_BEARER: &str = "urn:ietf:params:oauth:client-assertion-type:jwt-bearer";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const ASSERTION_LIFETIME_SECONDS: i64 = 60;
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ServiceConfig {
    token_endpoint: String,
    token_audience: Option<String>,
    service_origin: String,
}

pub(super) struct Service {
    token_endpoint: Url,
    audience: String,
    origin: Origin,
}

impl TryFrom<&ServiceConfig> for Service {
    type Error = InvalidRegistration;

    fn try_from(config: &ServiceConfig) -> Result<Self, Self::Error> {
        let token_endpoint = https_url(&config.token_endpoint)?;
        let service_origin = https_url(&config.service_origin)?;
        let audience = config
            .token_audience
            .as_ref()
            .unwrap_or(&config.token_endpoint);
        if service_origin.path() != "/"
            || service_origin.query().is_some()
            || audience.is_empty()
            || audience
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace())
        {
            return Err(InvalidRegistration);
        }
        Ok(Self {
            token_endpoint,
            audience: audience.clone(),
            origin: service_origin.origin(),
        })
    }
}

#[derive(Deserialize)]
pub(super) struct EndpointClaim {
    scope: Vec<String>,
    lineitem: Option<String>,
}

/// AGS request failure. Diagnostics omit credentials, learner data, and response bodies.
#[derive(Debug, Error)]
pub enum AgsError {
    /// The trusted AGS configuration or signing key is unusable.
    #[error("invalid AGS configuration")]
    Configuration,
    /// The verified launch lacks the requested permissions or a usable destination.
    #[error("launch is not authorized for the AGS operation")]
    Unauthorized,
    /// The score, maximum, or timestamp is invalid.
    #[error("invalid AGS score")]
    InvalidScore,
    /// Creating a fresh client assertion failed.
    #[error("could not create AGS client assertion")]
    Assertion,
    /// An HTTP request or response read failed.
    #[error("AGS transport failed")]
    Transport,
    /// The platform refused to issue an access token.
    #[error("AGS token endpoint returned HTTP {0}")]
    TokenStatus(u16),
    /// The score or result endpoint returned an unsuccessful status.
    #[error("AGS service returned HTTP {0}")]
    ServiceStatus(u16),
    /// The response exceeded the accepted size or did not match the operation.
    #[error("invalid AGS response")]
    InvalidResponse,
}

/// Progress sent with an authoritative, fully graded score.
#[derive(Clone, Copy, Serialize)]
pub enum ActivityProgress {
    /// The learner submitted a score and can still make another attempt.
    Submitted,
    /// The learner submitted a score and the activity has closed.
    Completed,
}

/// The platform's current result for the verified learner and line item.
#[derive(Debug, PartialEq)]
pub struct AgsResult {
    /// Score recorded by the platform.
    pub score: f64,
    /// Scale of the recorded score.
    pub score_maximum: f64,
}

/// AGS client for one trusted LTI registration.
///
/// Callers must consume the launch challenge before using a verified launch.
pub struct AgsClient<'a> {
    registration: &'a Registration,
    service: &'a Service,
    client: Client,
    assertion_header: Header,
    signing_key: EncodingKey,
}

#[derive(Serialize)]
struct Assertion<'a> {
    iss: &'a str,
    sub: &'a str,
    aud: &'a str,
    iat: i64,
    exp: i64,
    jti: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    token_type: String,
    scope: Option<String>,
    expires_in: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScorePayload<'a> {
    user_id: &'a str,
    score_given: f64,
    score_maximum: f64,
    timestamp: String,
    activity_progress: ActivityProgress,
    grading_progress: &'static str,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ResultUserId {
    String(String),
    Integer(u64),
}

impl ResultUserId {
    fn matches(&self, subject: &str) -> bool {
        match self {
            Self::String(id) => id == subject,
            Self::Integer(id) => id.to_string() == subject,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResultRecord {
    user_id: ResultUserId,
    score_of: Option<String>,
    result_score: Option<f64>,
    #[serde(default = "default_result_maximum")]
    result_maximum: f64,
}

/// A learner's grade access derived from a verified launch or a trusted stored grant.
pub struct AgsGrant<'a> {
    registration_scope: (&'a str, &'a str, &'a str),
    subject: &'a str,
    line_item: Url,
    scopes: &'a [String],
}

impl AgsGrant<'_> {
    /// Returns the validated single line item.
    #[must_use]
    pub fn line_item(&self) -> &str {
        self.line_item.as_str()
    }

    /// Returns the AGS scopes granted in the launch.
    #[must_use]
    pub fn scopes(&self) -> &[String] {
        self.scopes
    }
}

impl Registration {
    /// Extracts AGS authorization from a verified learner launch.
    ///
    /// Consume the launch challenge before persisting or using this grant.
    #[must_use]
    pub fn ags_grant<'launch>(&self, launch: &'launch VerifiedLaunch) -> Option<AgsGrant<'launch>> {
        if !launch.allowed_roles().iter().any(|role| role == LEARNER) {
            return None;
        }
        let claim = launch.ags.as_ref()?;
        self.restore_ags_grant(
            launch.registration_scope(),
            launch.subject(),
            claim.lineitem.as_deref()?,
            &claim.scope,
        )
        .ok()
    }

    /// Revalidates a grant read from trusted server-side storage.
    ///
    /// Supply only identity and authorization recorded together from a consumed
    /// verified learner launch. Keep the stored grant scoped to its resource link.
    ///
    /// # Errors
    ///
    /// Rejects an invalid subject, registration, service destination or missing permission.
    pub fn restore_ags_grant<'grant>(
        &self,
        registration_scope: (&'grant str, &'grant str, &'grant str),
        subject: &'grant str,
        line_item: &str,
        scopes: &'grant [String],
    ) -> Result<AgsGrant<'grant>, AgsError> {
        let service = self.ags.as_ref().ok_or(AgsError::Unauthorized)?;
        let line_item = https_url(line_item).map_err(|_| AgsError::Unauthorized)?;
        if self.registration_scope() != registration_scope
            || subject.trim().is_empty()
            || subject.contains('\0')
            || line_item.origin() != service.origin
            || line_item.path() == "/"
            || line_item.query_pairs().any(|(key, _)| key == "user_id")
            || !scopes
                .iter()
                .any(|scope| scope == SCORE_SCOPE || scope == RESULT_SCOPE)
        {
            return Err(AgsError::Unauthorized);
        }
        Ok(AgsGrant {
            registration_scope,
            subject,
            line_item,
            scopes,
        })
    }
}

fn default_result_maximum() -> f64 {
    1.0
}

impl<'a> AgsClient<'a> {
    /// Builds a client with the registered AGS endpoints and the tool's RSA key.
    /// Additional roots may be supplied for a platform using a private CA.
    ///
    /// # Errors
    ///
    /// Returns an error for missing configuration, an invalid key, or a TLS setup error.
    pub fn new(
        registration: &'a Registration,
        key_id: &str,
        private_key_pem: &[u8],
        extra_tls_roots: &[Certificate],
    ) -> Result<Self, AgsError> {
        let service = registration.ags.as_ref().ok_or(AgsError::Configuration)?;
        if key_id.is_empty()
            || key_id
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace())
        {
            return Err(AgsError::Configuration);
        }
        let pem = std::str::from_utf8(private_key_pem).map_err(|_| AgsError::Configuration)?;
        let key = RsaPrivateKey::from_pkcs8_pem(pem)
            .or_else(|_| RsaPrivateKey::from_pkcs1_pem(pem))
            .map_err(|_| AgsError::Configuration)?;
        if !(2048..=8192).contains(&key.n().bits()) {
            return Err(AgsError::Configuration);
        }
        let der = key.to_pkcs1_der().map_err(|_| AgsError::Configuration)?;
        let signing_key = EncodingKey::from_rsa_der(der.as_bytes());
        let mut assertion_header = Header::new(Algorithm::RS256);
        assertion_header.kid = Some(key_id.into());
        let mut builder = Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .timeout(REQUEST_TIMEOUT);
        for root in extra_tls_roots {
            builder = builder.add_root_certificate(root.clone());
        }
        let client = builder.build().map_err(|_| AgsError::Configuration)?;
        Ok(Self {
            registration,
            service,
            client,
            assertion_header,
            signing_key,
        })
    }

    /// Posts a score for the learner and line item in the verified launch.
    /// Use the same recorded timestamp when repeating the same score operation.
    ///
    /// # Errors
    ///
    /// Returns an error for an unauthorized launch, invalid score, or service failure.
    pub async fn post_score(
        &self,
        launch: &VerifiedLaunch,
        score_given: f64,
        score_maximum: f64,
        timestamp: OffsetDateTime,
        activity_progress: ActivityProgress,
    ) -> Result<(), AgsError> {
        let grant = self
            .registration
            .ags_grant(launch)
            .ok_or(AgsError::Unauthorized)?;
        self.post_score_for_grant(
            &grant,
            score_given,
            score_maximum,
            timestamp,
            activity_progress,
        )
        .await
    }

    /// Posts a score using the supplied learner's grant.
    ///
    /// # Errors
    ///
    /// Returns an error for an unauthorized grant, invalid score, or service failure.
    pub async fn post_score_for_grant(
        &self,
        grant: &AgsGrant<'_>,
        score_given: f64,
        score_maximum: f64,
        timestamp: OffsetDateTime,
        activity_progress: ActivityProgress,
    ) -> Result<(), AgsError> {
        let mut endpoint = self.line_item(grant, SCORE_SCOPE)?.clone();
        append_path(&mut endpoint, "scores")?;
        if !score_given.is_finite()
            || !score_maximum.is_finite()
            || score_maximum <= 0.0
            || score_given < 0.0
            || score_given > score_maximum
        {
            return Err(AgsError::InvalidScore);
        }
        let timestamp = timestamp
            .to_offset(time::UtcOffset::UTC)
            .format(&Rfc3339)
            .map_err(|_| AgsError::InvalidScore)?;
        let score = ScorePayload {
            user_id: grant.subject,
            score_given,
            score_maximum,
            timestamp,
            activity_progress,
            grading_progress: "FullyGraded",
        };
        let authorization = self.token(SCORE_SCOPE).await?;
        let response = self
            .client
            .post(endpoint)
            .header(CONTENT_TYPE, SCORE_MEDIA_TYPE)
            .header(AUTHORIZATION, authorization)
            .json(&score)
            .send()
            .await
            .map_err(|_| AgsError::Transport)?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(AgsError::ServiceStatus(response.status().as_u16()))
        }
    }

    /// Reads the learner's current result or returns an empty value if no grade exists.
    ///
    /// # Errors
    ///
    /// Returns an error for an unauthorized launch or an unsuccessful or invalid response.
    pub async fn get_result(&self, launch: &VerifiedLaunch) -> Result<Option<AgsResult>, AgsError> {
        let grant = self
            .registration
            .ags_grant(launch)
            .ok_or(AgsError::Unauthorized)?;
        self.get_result_for_grant(&grant).await
    }

    /// Reads the learner's current result using the supplied grant.
    ///
    /// # Errors
    ///
    /// Returns an error for an unauthorized grant or an unsuccessful or invalid response.
    pub async fn get_result_for_grant(
        &self,
        grant: &AgsGrant<'_>,
    ) -> Result<Option<AgsResult>, AgsError> {
        let line_item = self.line_item(grant, RESULT_SCOPE)?;
        let mut endpoint = line_item.clone();
        append_path(&mut endpoint, "results")?;
        endpoint
            .query_pairs_mut()
            .append_pair("user_id", grant.subject);
        let authorization = self.token(RESULT_SCOPE).await?;
        let response = self
            .client
            .get(endpoint)
            .header(ACCEPT, RESULT_MEDIA_TYPE)
            .header(AUTHORIZATION, authorization)
            .send()
            .await
            .map_err(|_| AgsError::Transport)?;
        if response.status() != StatusCode::OK {
            return Err(AgsError::ServiceStatus(response.status().as_u16()));
        }
        let results: Vec<ResultRecord> = read_json(response).await?;
        let result = match results.as_slice() {
            [] => return Ok(None),
            [result] if result.user_id.matches(grant.subject) => result,
            _ => return Err(AgsError::InvalidResponse),
        };
        let Some(score) = result.result_score else {
            return Ok(None);
        };
        if result
            .score_of
            .as_deref()
            .and_then(|url| https_url(url).ok())
            .as_ref()
            != Some(line_item)
            || !score.is_finite()
            || !result.result_maximum.is_finite()
            || result.result_maximum <= 0.0
        {
            return Err(AgsError::InvalidResponse);
        }
        Ok(Some(AgsResult {
            score,
            score_maximum: result.result_maximum,
        }))
    }

    fn line_item<'grant>(
        &self,
        grant: &'grant AgsGrant<'_>,
        required_scope: &str,
    ) -> Result<&'grant Url, AgsError> {
        if self.registration.registration_scope() != grant.registration_scope
            || self.service.origin != grant.line_item.origin()
            || !grant.scopes.iter().any(|scope| scope == required_scope)
        {
            return Err(AgsError::Unauthorized);
        }
        Ok(&grant.line_item)
    }

    async fn token(&self, scope: &str) -> Result<HeaderValue, AgsError> {
        let (_, client_id, _) = self.registration.registration_scope();
        let mut random = [0_u8; 16];
        getrandom::fill(&mut random).map_err(|_| AgsError::Assertion)?;
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let assertion = encode(
            &self.assertion_header,
            &Assertion {
                iss: client_id,
                sub: client_id,
                aud: &self.service.audience,
                iat: now,
                exp: now + ASSERTION_LIFETIME_SECONDS,
                jti: URL_SAFE_NO_PAD.encode(random),
            },
            &self.signing_key,
        )
        .map_err(|_| AgsError::Assertion)?;
        let response = self
            .client
            .post(self.service.token_endpoint.clone())
            .header(ACCEPT, "application/json")
            .form(&[
                ("grant_type", "client_credentials"),
                ("client_assertion_type", JWT_BEARER),
                ("client_assertion", &assertion),
                ("scope", scope),
            ])
            .send()
            .await
            .map_err(|_| AgsError::Transport)?;
        if response.status() != StatusCode::OK {
            return Err(AgsError::TokenStatus(response.status().as_u16()));
        }
        let token: TokenResponse = read_json(response).await?;
        if !token.token_type.eq_ignore_ascii_case("Bearer")
            || token
                .scope
                .as_ref()
                .is_some_and(|returned| returned != scope)
            || token.expires_in == Some(0)
            || !valid_bearer_token(&token.access_token)
        {
            return Err(AgsError::InvalidResponse);
        }
        let mut authorization = HeaderValue::from_str(&format!("Bearer {}", token.access_token))
            .map_err(|_| AgsError::InvalidResponse)?;
        authorization.set_sensitive(true);
        Ok(authorization)
    }
}

fn valid_bearer_token(token: &str) -> bool {
    let value = token.trim_end_matches('=');
    !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'+' | b'/')
        })
}

fn append_path(url: &mut Url, segment: &str) -> Result<(), AgsError> {
    url.path_segments_mut()
        .map_err(|()| AgsError::Unauthorized)?
        .pop_if_empty()
        .push(segment);
    Ok(())
}

async fn read_json<T: DeserializeOwned>(mut response: Response) -> Result<T, AgsError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| AgsError::Transport)? {
        if chunk.len() > MAX_RESPONSE_BYTES - body.len() {
            return Err(AgsError::InvalidResponse);
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| AgsError::InvalidResponse)
}
