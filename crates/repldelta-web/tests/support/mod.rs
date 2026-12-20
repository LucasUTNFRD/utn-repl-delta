use std::collections::BTreeMap;
use std::error::Error;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::HeaderMap;
use axum::http::header::{LOCATION, SET_COOKIE};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use rand::rngs::OsRng;
use rsa::RsaPrivateKey;
use rsa::pkcs1::EncodeRsaPrivateKey as _;
use rsa::traits::PublicKeyParts as _;
use serde_json::{Value, json};
use url::{Url, form_urlencoded};

pub(crate) const ISSUER: &str = "https://moodle.example.test";
pub(crate) const CLIENT: &str = "synthetic-tool";
pub(crate) const DEPLOYMENT: &str = "synthetic-deployment";
pub(crate) const TARGET: &str = "https://tool.example.test/activity?mode=synthetic";
pub(crate) const REDIRECT: &str = "https://tool.example.test/lti/launch";
pub(crate) const AUTH_ENDPOINT: &str = "https://moodle.example.test/auth?tenant=demo";
pub(crate) const LEARNER: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#Learner";
pub(crate) const KID: &str = "synthetic-key";
pub(crate) const SUBJECT: &str = "private-synthetic-subject";
pub(crate) const DEPLOYMENT_CLAIM: &str = "https://purl.imsglobal.org/spec/lti/claim/deployment_id";
pub(crate) const TYPE_CLAIM: &str = "https://purl.imsglobal.org/spec/lti/claim/message_type";
pub(crate) const VERSION_CLAIM: &str = "https://purl.imsglobal.org/spec/lti/claim/version";
pub(crate) const TARGET_CLAIM: &str = "https://purl.imsglobal.org/spec/lti/claim/target_link_uri";
pub(crate) const RESOURCE_CLAIM: &str = "https://purl.imsglobal.org/spec/lti/claim/resource_link";
pub(crate) const ROLES_CLAIM: &str = "https://purl.imsglobal.org/spec/lti/claim/roles";

pub(crate) type TestResult<T = ()> = Result<T, Box<dyn Error + Send + Sync>>;

pub(crate) struct Platform {
    pub(crate) jwk: Value,
    pub(crate) key: EncodingKey,
}

impl Platform {
    pub(crate) fn generate(kid: &str) -> TestResult<Self> {
        let key = RsaPrivateKey::new(&mut OsRng, 2048)?;
        let jwk = json!({
            "kty": "RSA", "kid": kid, "use": "sig", "alg": "RS256",
            "n": URL_SAFE_NO_PAD.encode(key.n().to_bytes_be()),
            "e": URL_SAFE_NO_PAD.encode(key.e().to_bytes_be()),
        });
        Ok(Self {
            jwk,
            key: EncodingKey::from_rsa_der(key.to_pkcs1_der()?.as_bytes()),
        })
    }
}

pub(crate) fn platform() -> TestResult<&'static Platform> {
    static PLATFORM: OnceLock<TestResult<Platform>> = OnceLock::new();
    let platform = PLATFORM.get_or_init(|| Platform::generate(KID));
    platform.as_ref().map_err(|error| error.to_string().into())
}

pub(crate) fn registration_json() -> TestResult<Value> {
    Ok(json!({
        "issuer": ISSUER,
        "client_id": CLIENT,
        "deployment_id": DEPLOYMENT,
        "target_link_uri": TARGET,
        "redirect_uri": REDIRECT,
        "authorization_endpoint": AUTH_ENDPOINT,
        "allowed_roles": [LEARNER],
        "jwks": { "keys": [platform()?.jwk] },
    }))
}

pub(crate) fn form_data(params: &[(&str, &str)]) -> String {
    form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params)
        .finish()
}

pub(crate) const LOGIN: [(&str, &str); 6] = [
    ("iss", ISSUER),
    ("login_hint", "opaque + hint &"),
    ("target_link_uri", TARGET),
    ("client_id", CLIENT),
    ("lti_deployment_id", DEPLOYMENT),
    ("lti_message_hint", " opaque + message hint & "),
];

pub(crate) struct LoginResponse {
    pub(crate) url: Url,
    pub(crate) cookie: String,
    parameters: BTreeMap<String, String>,
}

impl LoginResponse {
    pub(crate) fn from_headers(headers: &HeaderMap) -> TestResult<Self> {
        let url = Url::parse(headers[LOCATION].to_str()?)?;
        let parameters = url.query_pairs().into_owned().collect();
        let cookie = headers[SET_COOKIE].to_str()?.to_owned();
        Ok(Self {
            url,
            cookie,
            parameters,
        })
    }

    pub(crate) fn field(&self, key: &str) -> TestResult<&str> {
        Ok(self
            .parameters
            .get(key)
            .ok_or("missing redirect parameter")?)
    }

    pub(crate) fn cookie_pair(&self) -> TestResult<&str> {
        self.cookie
            .split(';')
            .next()
            .ok_or_else(|| "missing cookie".into())
    }
}

pub(crate) fn claims(nonce: &str) -> TestResult<Value> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(json!({
        "iss": ISSUER, "sub": SUBJECT, "aud": CLIENT,
        "iat": now, "exp": now + 120, "nonce": nonce,
        (DEPLOYMENT_CLAIM): DEPLOYMENT, (TYPE_CLAIM): "LtiResourceLinkRequest",
        (VERSION_CLAIM): "1.3.0", (TARGET_CLAIM): TARGET,
        (RESOURCE_CLAIM): { "id": "private-synthetic-resource" },
        (ROLES_CLAIM): [LEARNER],
    }))
}

pub(crate) fn token(claims: &Value, kid: Option<&str>, key: &EncodingKey) -> TestResult<String> {
    let mut header = Header::new(Algorithm::RS256);
    header.kid = kid.map(str::to_owned);
    Ok(encode(&header, claims, key)?)
}
