ALTER TABLE lti_sessions
    ADD COLUMN ags_lineitem text,
    ADD COLUMN ags_scopes text[] NOT NULL DEFAULT '{}',
    ADD CONSTRAINT lti_sessions_ags_grant_complete CHECK (
        (ags_lineitem IS NULL AND cardinality(ags_scopes) = 0)
        OR (ags_lineitem IS NOT NULL AND cardinality(ags_scopes) > 0
            AND roles @> ARRAY['http://purl.imsglobal.org/vocab/lis/v2/membership#Learner'])
    );

CREATE INDEX lti_sessions_ags_lookup ON lti_sessions
    (issuer, client_id, deployment_id, subject, resource_link_id, expires_at)
    WHERE ags_lineitem IS NOT NULL;
