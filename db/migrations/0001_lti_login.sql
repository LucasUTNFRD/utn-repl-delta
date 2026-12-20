CREATE TABLE lti_launch_challenges (
    state bytea PRIMARY KEY CHECK (octet_length(state) = 32),
    nonce text NOT NULL UNIQUE,
    browser_secret_digest bytea NOT NULL CHECK (octet_length(browser_secret_digest) = 32),
    issuer text NOT NULL,
    client_id text NOT NULL,
    deployment_id text NOT NULL,
    target_link_uri text NOT NULL,
    expires_at timestamptz NOT NULL
);

CREATE INDEX lti_launch_challenges_expiry ON lti_launch_challenges (expires_at);

CREATE TABLE lti_sessions (
    session_secret_digest bytea PRIMARY KEY CHECK (octet_length(session_secret_digest) = 32),
    launch_state bytea NOT NULL UNIQUE CHECK (octet_length(launch_state) = 32),
    issuer text NOT NULL,
    client_id text NOT NULL,
    deployment_id text NOT NULL,
    subject text NOT NULL,
    resource_link_id text NOT NULL,
    roles text[] NOT NULL CHECK (cardinality(roles) > 0),
    expires_at timestamptz NOT NULL
);

CREATE INDEX lti_sessions_expiry ON lti_sessions (expires_at);
