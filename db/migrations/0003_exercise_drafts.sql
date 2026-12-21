CREATE TABLE exercise_revisions (
    revision_id text PRIMARY KEY,
    title text NOT NULL,
    statement text NOT NULL,
    language text NOT NULL,
    starter_source text NOT NULL,
    visible_cases jsonb NOT NULL CHECK (jsonb_typeof(visible_cases) = 'array'),
    comparator text NOT NULL,
    max_score integer NOT NULL CHECK (max_score > 0)
);

CREATE TABLE exercise_hidden_cases (
    revision_id text PRIMARY KEY REFERENCES exercise_revisions,
    cases jsonb NOT NULL CHECK (jsonb_typeof(cases) = 'array')
);

CREATE TABLE exercise_activities (
    activity_id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    issuer text NOT NULL,
    client_id text NOT NULL,
    deployment_id text NOT NULL,
    resource_link_id text NOT NULL,
    revision_id text NOT NULL REFERENCES exercise_revisions,
    published_by text NOT NULL,
    published_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (issuer, client_id, deployment_id, resource_link_id)
);

CREATE TABLE exercise_drafts (
    activity_id bigint NOT NULL REFERENCES exercise_activities,
    subject text NOT NULL,
    version bigint NOT NULL CHECK (version > 0),
    source text NOT NULL CHECK (octet_length(source) <= 65536),
    PRIMARY KEY (activity_id, subject)
);

CREATE FUNCTION reject_exercise_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'published exercise data is immutable';
END;
$$;

CREATE TRIGGER immutable_exercise_revisions
    BEFORE UPDATE OR DELETE OR TRUNCATE ON exercise_revisions
    FOR EACH STATEMENT EXECUTE FUNCTION reject_exercise_mutation();
CREATE TRIGGER immutable_exercise_hidden_cases
    BEFORE UPDATE OR DELETE OR TRUNCATE ON exercise_hidden_cases
    FOR EACH STATEMENT EXECUTE FUNCTION reject_exercise_mutation();
CREATE TRIGGER immutable_exercise_activities
    BEFORE UPDATE OR DELETE OR TRUNCATE ON exercise_activities
    FOR EACH STATEMENT EXECUTE FUNCTION reject_exercise_mutation();

INSERT INTO exercise_revisions
    (revision_id, title, statement, language, starter_source, visible_cases, comparator, max_score)
VALUES (
    'sum-two-integers-v1',
    'Sum two integers',
    'Read two space-separated integers on one line. Print their sum followed by a newline.',
    'python',
    E'a, b = map(int, input().split())\n',
    '[{"input":"2 3\n","expected_output":"5\n"}]',
    'exact',
    100
);

INSERT INTO exercise_hidden_cases (revision_id, cases)
VALUES (
    'sum-two-integers-v1',
    '[{"input":"71432569 -81600437\n","expected_output":"-10167868\n"}]'
);
