//! Manual LTI 1.3 registration, resource link verification, and grade services.

pub mod ags;

use std::collections::HashMap;
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use jsonwebtoken::jwk::{AlgorithmParameters, JwkSet, KeyAlgorithm, KeyOperations, PublicKeyUse};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;
use url::Url;

const MAX_TOKEN_AGE_SECS: u64 = 300;
const MAX_ISSUED_AT_SKEW_SECS: u64 = 30;
const AUTHORIZATION_PARAMETERS: [&str; 10] = [
    "scope",
    "response_type",
    "response_mode",
    "prompt",
    "client_id",
    "redirect_uri",
    "login_hint",
    "lti_message_hint",
    "state",
    "nonce",
];

/// Trusted configuration supplied by the operator.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistrationConfig {
    issuer: String,
    client_id: String,
    deployment_id: String,
    authorization_endpoint: String,
    target_link_uri: String,
    redirect_uri: String,
    jwks: JwkSet,
    allowed_roles: Vec<String>,
    ags: Option<ags::ServiceConfig>,
}

/// Validated manual registration with the platform's public verification keys.
pub struct Registration {
    config: RegistrationConfig,
    authorization_endpoint: Url,
    tool_origin: String,
    keys: HashMap<String, DecodingKey>,
    validation: Validation,
    ags: Option<ags::Service>,
}

/// The untrusted parameters received when the platform initiates login.
#[derive(Deserialize)]
pub struct LoginRequest {
    iss: String,
    login_hint: String,
    target_link_uri: String,
    client_id: Option<String>,
    lti_deployment_id: Option<String>,
    lti_message_hint: Option<String>,
}

/// A login initiation matched to one registration.
pub struct Login<'a> {
    registration: &'a Registration,
    request: LoginRequest,
}

/// A verified LTI activity and user identity scoped to one deployment.
///
/// The caller must consume its browser challenge before acting on this identity.
pub struct VerifiedLaunch {
    registration_scope: (String, String, String),
    resource_link_id: String,
    subject: String,
    allowed_roles: Vec<String>,
    ags: Option<ags::EndpointClaim>,
}

impl VerifiedLaunch {
    /// Returns issuer, client ID, and deployment ID in that order.
    #[must_use]
    pub fn registration_scope(&self) -> (&str, &str, &str) {
        let (issuer, client_id, deployment_id) = &self.registration_scope;
        (issuer, client_id, deployment_id)
    }

    /// Returns the resource link ID.
    #[must_use]
    pub fn resource_link_id(&self) -> &str {
        &self.resource_link_id
    }

    /// Returns the platform's subject identifier.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// Returns the roles granted by the launch and listed in the registration.
    #[must_use]
    pub fn allowed_roles(&self) -> &[String] {
        &self.allowed_roles
    }
}

/// The manual registration is unusable.
#[derive(Debug)]
pub struct InvalidRegistration;

impl fmt::Display for InvalidRegistration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid LTI registration")
    }
}

impl std::error::Error for InvalidRegistration {}

/// The login or ID token failed validation.
#[derive(Debug)]
pub struct Rejected;

impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LTI request rejected")
    }
}

impl std::error::Error for Rejected {}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    Single(String),
    Multiple(Vec<String>),
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    aud: Audience,
    azp: Option<String>,
    iat: u64,
    exp: u64,
    nbf: Option<u64>,
    nonce: String,
    sub: String,
    #[serde(rename = "https://purl.imsglobal.org/spec/lti/claim/deployment_id")]
    deployment_id: String,
    #[serde(rename = "https://purl.imsglobal.org/spec/lti/claim/message_type")]
    message_type: String,
    #[serde(rename = "https://purl.imsglobal.org/spec/lti/claim/version")]
    version: String,
    #[serde(rename = "https://purl.imsglobal.org/spec/lti/claim/target_link_uri")]
    target_link_uri: String,
    #[serde(rename = "https://purl.imsglobal.org/spec/lti/claim/resource_link")]
    resource_link: ResourceLink,
    #[serde(rename = "https://purl.imsglobal.org/spec/lti/claim/roles")]
    roles: Vec<String>,
    #[serde(rename = "https://purl.imsglobal.org/spec/lti-ags/claim/endpoint")]
    ags: Option<ags::EndpointClaim>,
}

#[derive(Deserialize)]
struct ResourceLink {
    id: String,
}

impl TryFrom<RegistrationConfig> for Registration {
    type Error = InvalidRegistration;

    fn try_from(config: RegistrationConfig) -> Result<Self, Self::Error> {
        let issuer = https_url(&config.issuer)?;
        let authorization_endpoint = https_url(&config.authorization_endpoint)?;
        let target = https_url(&config.target_link_uri)?;
        let redirect = https_url(&config.redirect_uri)?;
        if issuer.query().is_some()
            || redirect.origin() != target.origin()
            || redirect.path() != "/lti/launch"
            || redirect.query().is_some()
            || config.client_id.trim().is_empty()
            || config.client_id.contains('\0')
            || config.deployment_id.trim().is_empty()
            || config.deployment_id.contains('\0')
            || config.allowed_roles.is_empty()
            || !config.allowed_roles.iter().all(|role| valid_role(role))
            || authorization_endpoint
                .query_pairs()
                .any(|(name, _)| AUTHORIZATION_PARAMETERS.contains(&name.as_ref()))
        {
            return Err(InvalidRegistration);
        }

        let mut keys = HashMap::new();
        for jwk in &config.jwks.keys {
            let common = &jwk.common;
            if !matches!(jwk.algorithm, AlgorithmParameters::RSA(_))
                || !matches!(common.key_algorithm, None | Some(KeyAlgorithm::RS256))
                || !matches!(common.public_key_use, None | Some(PublicKeyUse::Signature))
                || common
                    .key_operations
                    .as_ref()
                    .is_some_and(|operations| operations.as_slice() != [KeyOperations::Verify])
            {
                continue;
            }
            let kid = common
                .key_id
                .as_ref()
                .filter(|id| !id.trim().is_empty())
                .ok_or(InvalidRegistration)?;
            let key = DecodingKey::from_jwk(jwk).map_err(|_| InvalidRegistration)?;
            if keys.insert(kid.clone(), key).is_some() {
                return Err(InvalidRegistration);
            }
        }
        if keys.is_empty() {
            return Err(InvalidRegistration);
        }

        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&[&config.issuer]);
        validation.set_audience(&[&config.client_id]);
        validation.set_required_spec_claims(&["iss", "aud", "exp", "sub"]);
        validation.validate_nbf = true;
        validation.leeway = 0;
        let ags = config
            .ags
            .as_ref()
            .map(ags::Service::try_from)
            .transpose()?;
        Ok(Self {
            config,
            authorization_endpoint,
            tool_origin: target.origin().ascii_serialization(),
            keys,
            validation,
            ags,
        })
    }
}

fn https_url(raw: &str) -> Result<Url, InvalidRegistration> {
    let url = Url::parse(raw).map_err(|_| InvalidRegistration)?;
    if !raw.starts_with("https://")
        || raw
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\\')
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(InvalidRegistration);
    }
    Ok(url)
}

fn valid_role(role: &str) -> bool {
    !role.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        && Url::parse(role).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
}

impl Registration {
    /// Returns issuer, client ID, and deployment ID in that order.
    #[must_use]
    pub fn registration_scope(&self) -> (&str, &str, &str) {
        let config = &self.config;
        (&config.issuer, &config.client_id, &config.deployment_id)
    }

    /// Returns the configured tool origin in its browser-serialized form.
    #[must_use]
    pub fn tool_origin(&self) -> &str {
        &self.tool_origin
    }

    /// Returns the configured activity target.
    #[must_use]
    pub fn target_link_uri(&self) -> &str {
        &self.config.target_link_uri
    }

    /// Match an unsigned login request to this registration.
    ///
    /// Requires a login hint. A supplied LTI message hint must be nonempty.
    ///
    /// # Errors
    ///
    /// Rejects invalid hints or mismatched registration identifiers or target.
    pub fn begin_login(&self, request: LoginRequest) -> Result<Login<'_>, Rejected> {
        if request.iss != self.config.issuer
            || request.login_hint.trim().is_empty()
            || request
                .lti_message_hint
                .as_ref()
                .is_some_and(String::is_empty)
            || request.target_link_uri != self.config.target_link_uri
            || request
                .client_id
                .as_ref()
                .is_some_and(|id| id != &self.config.client_id)
            || request
                .lti_deployment_id
                .as_ref()
                .is_some_and(|id| id != &self.config.deployment_id)
        {
            return Err(Rejected);
        }
        Ok(Login {
            registration: self,
            request,
        })
    }

    /// Check the signed ID token against the registration and the expected nonce.
    ///
    /// # Errors
    ///
    /// Rejects invalid signatures, claims, roles, or nonces.
    pub fn verify_launch(&self, token: &str, nonce: &str) -> Result<VerifiedLaunch, Rejected> {
        let header = decode_header(token).map_err(|_| Rejected)?;
        if header.alg != Algorithm::RS256 || header.crit.is_some() {
            return Err(Rejected);
        }
        let key = header
            .kid
            .as_ref()
            .and_then(|kid| self.keys.get(kid))
            .ok_or(Rejected)?;
        let claims = decode::<Claims>(token, key, &self.validation)
            .map_err(|_| Rejected)?
            .claims;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Rejected)?
            .as_secs();
        let audiences = match &claims.aud {
            Audience::Single(audience) => std::slice::from_ref(audience),
            Audience::Multiple(audiences) => audiences,
        };

        if audiences
            .iter()
            .any(|audience| audience != &self.config.client_id)
            || (audiences.len() > 1 && claims.azp.is_none())
            || claims
                .azp
                .as_ref()
                .is_some_and(|id| id != &self.config.client_id)
            || claims.iat > now.saturating_add(MAX_ISSUED_AT_SKEW_SECS)
            || now.saturating_sub(claims.iat) > MAX_TOKEN_AGE_SECS
            || claims.exp <= now
            || claims.exp <= claims.iat
            || claims.nbf.is_some_and(|nbf| nbf > now)
            || claims.nonce != nonce
            || claims.deployment_id != self.config.deployment_id
            || claims.message_type != "LtiResourceLinkRequest"
            || claims.version != "1.3.0"
            || claims.target_link_uri != self.config.target_link_uri
            || claims.resource_link.id.trim().is_empty()
            || claims.resource_link.id.contains('\0')
            || claims.sub.trim().is_empty()
            || claims.sub.contains('\0')
        {
            return Err(Rejected);
        }

        let allowed_roles: Vec<_> = claims
            .roles
            .into_iter()
            .filter(|role| self.config.allowed_roles.contains(role))
            .collect();
        if allowed_roles.is_empty() {
            return Err(Rejected);
        }

        Ok(VerifiedLaunch {
            registration_scope: (
                claims.iss,
                self.config.client_id.clone(),
                claims.deployment_id,
            ),
            resource_link_id: claims.resource_link.id,
            subject: claims.sub,
            allowed_roles,
            ags: claims.ags,
        })
    }
}

impl Login<'_> {
    /// Build an `OpenID` Connect form POST authorization request.
    #[must_use]
    pub fn authorization_url(&self, state: &str, nonce: &str) -> Url {
        let mut url = self.registration.authorization_endpoint.clone();
        let mut query = url.query_pairs_mut();
        query.extend_pairs([
            ("scope", "openid"),
            ("response_type", "id_token"),
            ("response_mode", "form_post"),
            ("prompt", "none"),
            ("client_id", &self.registration.config.client_id),
            ("redirect_uri", &self.registration.config.redirect_uri),
            ("login_hint", &self.request.login_hint),
            ("state", state),
            ("nonce", nonce),
        ]);
        if let Some(hint) = &self.request.lti_message_hint {
            query.append_pair("lti_message_hint", hint);
        }
        drop(query);
        url
    }
}
