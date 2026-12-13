
CREATE TABLE alert_rule_channel (
    alert_rule_id bigint NOT NULL,
    notification_channel_id bigint NOT NULL
);
ALTER TABLE ONLY alert_rule_channel ALTER COLUMN alert_rule_id SET (pg_attver=91873336);
ALTER TABLE ONLY alert_rule_channel ALTER COLUMN notification_channel_id SET (pg_attver=91873336);

CREATE TABLE alert_rules (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    name character varying(255) NOT NULL,
    trigger character varying(32) NOT NULL,
    threshold_count integer,
    threshold_window_minutes integer,
    environment character varying(64),
    cooldown_minutes integer DEFAULT 60 NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    last_fired_at timestamp(0) without time zone,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone,
    min_level character varying(16)
);
ALTER TABLE ONLY alert_rules ALTER COLUMN id SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN project_id SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN name SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN trigger SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN threshold_count SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN threshold_window_minutes SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN environment SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN cooldown_minutes SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN is_active SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN last_fired_at SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN created_at SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN updated_at SET (pg_attver=91849424);
ALTER TABLE ONLY alert_rules ALTER COLUMN min_level SET (pg_attver=92054920);

CREATE SEQUENCE alert_rules_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE alert_rules_id_seq OWNED BY alert_rules.id;

CREATE TABLE cache (
    key character varying(255) NOT NULL,
    value text NOT NULL,
    expiration bigint NOT NULL
);
ALTER TABLE ONLY cache ALTER COLUMN key SET (pg_attver=91304584);
ALTER TABLE ONLY cache ALTER COLUMN value SET (pg_attver=91304584);
ALTER TABLE ONLY cache ALTER COLUMN expiration SET (pg_attver=91304584);

CREATE TABLE cache_locks (
    key character varying(255) NOT NULL,
    owner character varying(255) NOT NULL,
    expiration bigint NOT NULL
);
ALTER TABLE ONLY cache_locks ALTER COLUMN key SET (pg_attver=91319112);
ALTER TABLE ONLY cache_locks ALTER COLUMN owner SET (pg_attver=91319112);
ALTER TABLE ONLY cache_locks ALTER COLUMN expiration SET (pg_attver=91319112);

CREATE TABLE environments (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    name character varying(64) NOT NULL,
    is_hidden boolean DEFAULT false NOT NULL,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY environments ALTER COLUMN id SET (pg_attver=91640856);
ALTER TABLE ONLY environments ALTER COLUMN project_id SET (pg_attver=91640856);
ALTER TABLE ONLY environments ALTER COLUMN name SET (pg_attver=91640856);
ALTER TABLE ONLY environments ALTER COLUMN is_hidden SET (pg_attver=91640856);
ALTER TABLE ONLY environments ALTER COLUMN created_at SET (pg_attver=91640856);
ALTER TABLE ONLY environments ALTER COLUMN updated_at SET (pg_attver=91640856);

CREATE SEQUENCE environments_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE environments_id_seq OWNED BY environments.id;

CREATE TABLE event_tags (
    id bigint NOT NULL,
    event_id bigint NOT NULL,
    project_id bigint NOT NULL,
    issue_id bigint NOT NULL,
    key character varying(64) NOT NULL,
    value character varying(200) NOT NULL
);
ALTER TABLE ONLY event_tags ALTER COLUMN id SET (pg_attver=91763608);
ALTER TABLE ONLY event_tags ALTER COLUMN event_id SET (pg_attver=91763608);
ALTER TABLE ONLY event_tags ALTER COLUMN project_id SET (pg_attver=91763608);
ALTER TABLE ONLY event_tags ALTER COLUMN issue_id SET (pg_attver=91763608);
ALTER TABLE ONLY event_tags ALTER COLUMN key SET (pg_attver=91763608);
ALTER TABLE ONLY event_tags ALTER COLUMN value SET (pg_attver=91763608);

CREATE SEQUENCE event_tags_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE event_tags_id_seq OWNED BY event_tags.id;

CREATE TABLE events (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    issue_id bigint NOT NULL,
    event_id uuid NOT NULL,
    received_at timestamp(0) without time zone NOT NULL,
    occurred_at timestamp(0) without time zone,
    environment character varying(64),
    release character varying(200),
    level character varying(16) NOT NULL,
    platform character varying(32),
    user_id character varying(128),
    payload bytea NOT NULL,
    payload_size integer NOT NULL
);
ALTER TABLE ONLY events ALTER COLUMN id SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN project_id SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN issue_id SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN event_id SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN received_at SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN occurred_at SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN environment SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN release SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN level SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN platform SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN user_id SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN payload SET (pg_attver=91720760);
ALTER TABLE ONLY events ALTER COLUMN payload_size SET (pg_attver=91720760);

CREATE SEQUENCE events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE events_id_seq OWNED BY events.id;

CREATE TABLE failed_jobs (
    id bigint NOT NULL,
    uuid character varying(255) NOT NULL,
    connection character varying(255) NOT NULL,
    queue character varying(255) NOT NULL,
    payload text NOT NULL,
    exception text NOT NULL,
    failed_at timestamp(0) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);
ALTER TABLE ONLY failed_jobs ALTER COLUMN id SET (pg_attver=91377144);
ALTER TABLE ONLY failed_jobs ALTER COLUMN uuid SET (pg_attver=91377144);
ALTER TABLE ONLY failed_jobs ALTER COLUMN connection SET (pg_attver=91377144);
ALTER TABLE ONLY failed_jobs ALTER COLUMN queue SET (pg_attver=91377144);
ALTER TABLE ONLY failed_jobs ALTER COLUMN payload SET (pg_attver=91377144);
ALTER TABLE ONLY failed_jobs ALTER COLUMN exception SET (pg_attver=91377144);
ALTER TABLE ONLY failed_jobs ALTER COLUMN failed_at SET (pg_attver=91377144);

CREATE SEQUENCE failed_jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE failed_jobs_id_seq OWNED BY failed_jobs.id;

CREATE TABLE issue_activity (
    id bigint NOT NULL,
    issue_id bigint NOT NULL,
    user_id bigint,
    type character varying(32) NOT NULL,
    data json,
    created_at timestamp(0) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);
ALTER TABLE ONLY issue_activity ALTER COLUMN id SET (pg_attver=91964184);
ALTER TABLE ONLY issue_activity ALTER COLUMN issue_id SET (pg_attver=91964184);
ALTER TABLE ONLY issue_activity ALTER COLUMN user_id SET (pg_attver=91964184);
ALTER TABLE ONLY issue_activity ALTER COLUMN type SET (pg_attver=91964184);
ALTER TABLE ONLY issue_activity ALTER COLUMN data SET (pg_attver=91964184);
ALTER TABLE ONLY issue_activity ALTER COLUMN created_at SET (pg_attver=91964184);

CREATE SEQUENCE issue_activity_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE issue_activity_id_seq OWNED BY issue_activity.id;

CREATE TABLE issue_comments (
    id bigint NOT NULL,
    issue_id bigint NOT NULL,
    user_id bigint,
    body text NOT NULL,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY issue_comments ALTER COLUMN id SET (pg_attver=91934360);
ALTER TABLE ONLY issue_comments ALTER COLUMN issue_id SET (pg_attver=91934360);
ALTER TABLE ONLY issue_comments ALTER COLUMN user_id SET (pg_attver=91934360);
ALTER TABLE ONLY issue_comments ALTER COLUMN body SET (pg_attver=91934360);
ALTER TABLE ONLY issue_comments ALTER COLUMN created_at SET (pg_attver=91934360);
ALTER TABLE ONLY issue_comments ALTER COLUMN updated_at SET (pg_attver=91934360);

CREATE SEQUENCE issue_comments_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE issue_comments_id_seq OWNED BY issue_comments.id;

CREATE TABLE issue_environments (
    project_id bigint NOT NULL,
    issue_id bigint NOT NULL,
    environment character varying(64) NOT NULL
);

CREATE TABLE issue_hourly_counts (
    issue_id bigint NOT NULL,
    project_id bigint NOT NULL,
    hour timestamp(0) without time zone NOT NULL,
    count integer DEFAULT 0 NOT NULL
);
ALTER TABLE ONLY issue_hourly_counts ALTER COLUMN issue_id SET (pg_attver=91784680);
ALTER TABLE ONLY issue_hourly_counts ALTER COLUMN project_id SET (pg_attver=91784680);
ALTER TABLE ONLY issue_hourly_counts ALTER COLUMN hour SET (pg_attver=91784680);
ALTER TABLE ONLY issue_hourly_counts ALTER COLUMN count SET (pg_attver=91784680);

CREATE TABLE issue_releases (
    project_id bigint NOT NULL,
    issue_id bigint NOT NULL,
    release character varying(200) NOT NULL
);

CREATE TABLE issue_signals (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    issue_id bigint NOT NULL,
    kind character varying(32) NOT NULL,
    event_id uuid,
    alert_rule_id bigint,
    data json,
    created_at timestamp(0) without time zone NOT NULL,
    processed_at timestamp(0) without time zone,
    attempts smallint DEFAULT '0'::smallint NOT NULL
);
ALTER TABLE ONLY issue_signals ALTER COLUMN id SET (pg_attver=91892192);
ALTER TABLE ONLY issue_signals ALTER COLUMN project_id SET (pg_attver=91892192);
ALTER TABLE ONLY issue_signals ALTER COLUMN issue_id SET (pg_attver=91892192);
ALTER TABLE ONLY issue_signals ALTER COLUMN kind SET (pg_attver=91892192);
ALTER TABLE ONLY issue_signals ALTER COLUMN event_id SET (pg_attver=91892192);
ALTER TABLE ONLY issue_signals ALTER COLUMN alert_rule_id SET (pg_attver=91892192);
ALTER TABLE ONLY issue_signals ALTER COLUMN data SET (pg_attver=91892192);
ALTER TABLE ONLY issue_signals ALTER COLUMN created_at SET (pg_attver=91892192);
ALTER TABLE ONLY issue_signals ALTER COLUMN processed_at SET (pg_attver=91892192);
ALTER TABLE ONLY issue_signals ALTER COLUMN attempts SET (pg_attver=91892192);

CREATE SEQUENCE issue_signals_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE issue_signals_id_seq OWNED BY issue_signals.id;

CREATE TABLE issues (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    fingerprint character varying(64) NOT NULL,
    secondary_hash character varying(64),
    grouping_version smallint DEFAULT '1'::smallint NOT NULL,
    title character varying(1024) NOT NULL,
    culprit character varying(1024),
    level character varying(16) NOT NULL,
    platform character varying(32),
    status character varying(20) DEFAULT 'unresolved'::character varying NOT NULL,
    is_regression boolean DEFAULT false NOT NULL,
    regressed_at timestamp(0) without time zone,
    resolved_at timestamp(0) without time zone,
    resolved_in_release character varying(200),
    muted_until timestamp(0) without time zone,
    assigned_user_id bigint,
    first_seen timestamp(0) without time zone NOT NULL,
    last_seen timestamp(0) without time zone NOT NULL,
    times_seen bigint DEFAULT '0'::bigint NOT NULL,
    users_seen integer DEFAULT 0 NOT NULL,
    first_release character varying(200),
    last_release character varying(200),
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY issues ALTER COLUMN id SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN project_id SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN fingerprint SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN secondary_hash SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN grouping_version SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN title SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN culprit SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN level SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN platform SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN status SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN is_regression SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN regressed_at SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN resolved_at SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN resolved_in_release SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN muted_until SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN assigned_user_id SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN first_seen SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN last_seen SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN times_seen SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN users_seen SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN first_release SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN last_release SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN created_at SET (pg_attver=91671632);
ALTER TABLE ONLY issues ALTER COLUMN updated_at SET (pg_attver=91671632);

CREATE SEQUENCE issues_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE issues_id_seq OWNED BY issues.id;

CREATE TABLE job_batches (
    id character varying(255) NOT NULL,
    name character varying(255) NOT NULL,
    total_jobs integer NOT NULL,
    pending_jobs integer NOT NULL,
    failed_jobs integer NOT NULL,
    failed_job_ids text NOT NULL,
    options text,
    cancelled_at integer,
    created_at integer NOT NULL,
    finished_at integer
);
ALTER TABLE ONLY job_batches ALTER COLUMN id SET (pg_attver=91357944);
ALTER TABLE ONLY job_batches ALTER COLUMN name SET (pg_attver=91357944);
ALTER TABLE ONLY job_batches ALTER COLUMN total_jobs SET (pg_attver=91357944);
ALTER TABLE ONLY job_batches ALTER COLUMN pending_jobs SET (pg_attver=91357944);
ALTER TABLE ONLY job_batches ALTER COLUMN failed_jobs SET (pg_attver=91357944);
ALTER TABLE ONLY job_batches ALTER COLUMN failed_job_ids SET (pg_attver=91357944);
ALTER TABLE ONLY job_batches ALTER COLUMN options SET (pg_attver=91357944);
ALTER TABLE ONLY job_batches ALTER COLUMN cancelled_at SET (pg_attver=91357944);
ALTER TABLE ONLY job_batches ALTER COLUMN created_at SET (pg_attver=91357944);
ALTER TABLE ONLY job_batches ALTER COLUMN finished_at SET (pg_attver=91357944);

CREATE TABLE jobs (
    id bigint NOT NULL,
    queue character varying(255) NOT NULL,
    payload text NOT NULL,
    attempts smallint NOT NULL,
    reserved_at integer,
    available_at integer NOT NULL,
    created_at integer NOT NULL
);
ALTER TABLE ONLY jobs ALTER COLUMN id SET (pg_attver=91340368);
ALTER TABLE ONLY jobs ALTER COLUMN queue SET (pg_attver=91340368);
ALTER TABLE ONLY jobs ALTER COLUMN payload SET (pg_attver=91340368);
ALTER TABLE ONLY jobs ALTER COLUMN attempts SET (pg_attver=91340368);
ALTER TABLE ONLY jobs ALTER COLUMN reserved_at SET (pg_attver=91340368);
ALTER TABLE ONLY jobs ALTER COLUMN available_at SET (pg_attver=91340368);
ALTER TABLE ONLY jobs ALTER COLUMN created_at SET (pg_attver=91340368);

CREATE SEQUENCE jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE jobs_id_seq OWNED BY jobs.id;

CREATE TABLE migrations (
    id integer NOT NULL,
    migration character varying(255) NOT NULL,
    batch integer NOT NULL
);
ALTER TABLE ONLY migrations ALTER COLUMN id SET (pg_attver=91234664);
ALTER TABLE ONLY migrations ALTER COLUMN migration SET (pg_attver=91234664);
ALTER TABLE ONLY migrations ALTER COLUMN batch SET (pg_attver=91234664);

CREATE SEQUENCE migrations_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE migrations_id_seq OWNED BY migrations.id;

CREATE TABLE notification_channels (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    type character varying(20) NOT NULL,
    name character varying(255) NOT NULL,
    config text NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    last_error text,
    last_error_at timestamp(0) without time zone,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY notification_channels ALTER COLUMN id SET (pg_attver=91819056);
ALTER TABLE ONLY notification_channels ALTER COLUMN organization_id SET (pg_attver=91819056);
ALTER TABLE ONLY notification_channels ALTER COLUMN type SET (pg_attver=91819056);
ALTER TABLE ONLY notification_channels ALTER COLUMN name SET (pg_attver=91819056);
ALTER TABLE ONLY notification_channels ALTER COLUMN config SET (pg_attver=91819056);
ALTER TABLE ONLY notification_channels ALTER COLUMN is_active SET (pg_attver=91819056);
ALTER TABLE ONLY notification_channels ALTER COLUMN last_error SET (pg_attver=91819056);
ALTER TABLE ONLY notification_channels ALTER COLUMN last_error_at SET (pg_attver=91819056);
ALTER TABLE ONLY notification_channels ALTER COLUMN created_at SET (pg_attver=91819056);
ALTER TABLE ONLY notification_channels ALTER COLUMN updated_at SET (pg_attver=91819056);

CREATE SEQUENCE notification_channels_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE notification_channels_id_seq OWNED BY notification_channels.id;

CREATE TABLE organization_invitations (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    email character varying(255) NOT NULL,
    role character varying(20) DEFAULT 'member'::character varying NOT NULL,
    token_hash character varying(64) NOT NULL,
    invited_by_user_id bigint,
    expires_at timestamp(0) without time zone NOT NULL,
    accepted_at timestamp(0) without time zone,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY organization_invitations ALTER COLUMN id SET (pg_attver=92028656);
ALTER TABLE ONLY organization_invitations ALTER COLUMN organization_id SET (pg_attver=92028656);
ALTER TABLE ONLY organization_invitations ALTER COLUMN email SET (pg_attver=92028656);
ALTER TABLE ONLY organization_invitations ALTER COLUMN role SET (pg_attver=92028656);
ALTER TABLE ONLY organization_invitations ALTER COLUMN token_hash SET (pg_attver=92028656);
ALTER TABLE ONLY organization_invitations ALTER COLUMN invited_by_user_id SET (pg_attver=92028656);
ALTER TABLE ONLY organization_invitations ALTER COLUMN expires_at SET (pg_attver=92028656);
ALTER TABLE ONLY organization_invitations ALTER COLUMN accepted_at SET (pg_attver=92028656);
ALTER TABLE ONLY organization_invitations ALTER COLUMN created_at SET (pg_attver=92028656);
ALTER TABLE ONLY organization_invitations ALTER COLUMN updated_at SET (pg_attver=92028656);

CREATE SEQUENCE organization_invitations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE organization_invitations_id_seq OWNED BY organization_invitations.id;

CREATE TABLE organization_user (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    user_id bigint NOT NULL,
    role character varying(20) DEFAULT 'member'::character varying NOT NULL,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY organization_user ALTER COLUMN id SET (pg_attver=91464240);
ALTER TABLE ONLY organization_user ALTER COLUMN organization_id SET (pg_attver=91464240);
ALTER TABLE ONLY organization_user ALTER COLUMN user_id SET (pg_attver=91464240);
ALTER TABLE ONLY organization_user ALTER COLUMN role SET (pg_attver=91464240);
ALTER TABLE ONLY organization_user ALTER COLUMN created_at SET (pg_attver=91464240);
ALTER TABLE ONLY organization_user ALTER COLUMN updated_at SET (pg_attver=91464240);

CREATE SEQUENCE organization_user_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE organization_user_id_seq OWNED BY organization_user.id;

CREATE TABLE organizations (
    id bigint NOT NULL,
    name character varying(255) NOT NULL,
    slug character varying(255) NOT NULL,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY organizations ALTER COLUMN id SET (pg_attver=91442792);
ALTER TABLE ONLY organizations ALTER COLUMN name SET (pg_attver=91442792);
ALTER TABLE ONLY organizations ALTER COLUMN slug SET (pg_attver=91442792);
ALTER TABLE ONLY organizations ALTER COLUMN created_at SET (pg_attver=91442792);
ALTER TABLE ONLY organizations ALTER COLUMN updated_at SET (pg_attver=91442792);

CREATE SEQUENCE organizations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE organizations_id_seq OWNED BY organizations.id;

CREATE TABLE password_reset_tokens (
    email character varying(255) NOT NULL,
    token character varying(255) NOT NULL,
    created_at timestamp(0) without time zone
);
ALTER TABLE ONLY password_reset_tokens ALTER COLUMN email SET (pg_attver=91268688);
ALTER TABLE ONLY password_reset_tokens ALTER COLUMN token SET (pg_attver=91268688);
ALTER TABLE ONLY password_reset_tokens ALTER COLUMN created_at SET (pg_attver=91268688);

CREATE TABLE personal_access_tokens (
    id bigint NOT NULL,
    tokenable_type character varying(255) NOT NULL,
    tokenable_id bigint NOT NULL,
    name text NOT NULL,
    token character varying(64) NOT NULL,
    abilities text,
    last_used_at timestamp(0) without time zone,
    expires_at timestamp(0) without time zone,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY personal_access_tokens ALTER COLUMN id SET (pg_attver=91999280);
ALTER TABLE ONLY personal_access_tokens ALTER COLUMN tokenable_type SET (pg_attver=91999280);
ALTER TABLE ONLY personal_access_tokens ALTER COLUMN tokenable_id SET (pg_attver=91999280);
ALTER TABLE ONLY personal_access_tokens ALTER COLUMN name SET (pg_attver=91999280);
ALTER TABLE ONLY personal_access_tokens ALTER COLUMN token SET (pg_attver=91999280);
ALTER TABLE ONLY personal_access_tokens ALTER COLUMN abilities SET (pg_attver=91999280);
ALTER TABLE ONLY personal_access_tokens ALTER COLUMN last_used_at SET (pg_attver=91999280);
ALTER TABLE ONLY personal_access_tokens ALTER COLUMN expires_at SET (pg_attver=91999280);
ALTER TABLE ONLY personal_access_tokens ALTER COLUMN created_at SET (pg_attver=91999280);
ALTER TABLE ONLY personal_access_tokens ALTER COLUMN updated_at SET (pg_attver=91999280);

CREATE SEQUENCE personal_access_tokens_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE personal_access_tokens_id_seq OWNED BY personal_access_tokens.id;

CREATE TABLE project_keys (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    name character varying(100) NOT NULL,
    kind character varying(20) NOT NULL,
    public_key character varying(64) NOT NULL,
    scope character varying(32),
    is_active boolean DEFAULT true NOT NULL,
    rate_limit_per_minute integer,
    last_used_at timestamp(0) without time zone,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY project_keys ALTER COLUMN id SET (pg_attver=91594440);
ALTER TABLE ONLY project_keys ALTER COLUMN project_id SET (pg_attver=91594440);
ALTER TABLE ONLY project_keys ALTER COLUMN name SET (pg_attver=91594440);
ALTER TABLE ONLY project_keys ALTER COLUMN kind SET (pg_attver=91594440);
ALTER TABLE ONLY project_keys ALTER COLUMN public_key SET (pg_attver=91594440);
ALTER TABLE ONLY project_keys ALTER COLUMN scope SET (pg_attver=91594440);
ALTER TABLE ONLY project_keys ALTER COLUMN is_active SET (pg_attver=91594440);
ALTER TABLE ONLY project_keys ALTER COLUMN rate_limit_per_minute SET (pg_attver=91594440);
ALTER TABLE ONLY project_keys ALTER COLUMN last_used_at SET (pg_attver=91594440);
ALTER TABLE ONLY project_keys ALTER COLUMN created_at SET (pg_attver=91594440);
ALTER TABLE ONLY project_keys ALTER COLUMN updated_at SET (pg_attver=91594440);

CREATE SEQUENCE project_keys_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE project_keys_id_seq OWNED BY project_keys.id;

CREATE TABLE projects (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    team_id bigint,
    name character varying(255) NOT NULL,
    slug character varying(255) NOT NULL,
    platform character varying(32),
    grouping_version smallint DEFAULT '1'::smallint NOT NULL,
    scrub_defaults boolean DEFAULT true NOT NULL,
    scrub_rules json,
    rate_limit_per_minute integer,
    event_retention_days smallint DEFAULT '90'::smallint NOT NULL,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY projects ALTER COLUMN id SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN organization_id SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN team_id SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN name SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN slug SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN platform SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN grouping_version SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN scrub_defaults SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN scrub_rules SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN rate_limit_per_minute SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN event_retention_days SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN created_at SET (pg_attver=91559648);
ALTER TABLE ONLY projects ALTER COLUMN updated_at SET (pg_attver=91559648);

CREATE SEQUENCE projects_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE projects_id_seq OWNED BY projects.id;

CREATE TABLE releases (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    version character varying(200) NOT NULL,
    released_at timestamp(0) without time zone,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY releases ALTER COLUMN id SET (pg_attver=91620352);
ALTER TABLE ONLY releases ALTER COLUMN project_id SET (pg_attver=91620352);
ALTER TABLE ONLY releases ALTER COLUMN version SET (pg_attver=91620352);
ALTER TABLE ONLY releases ALTER COLUMN released_at SET (pg_attver=91620352);
ALTER TABLE ONLY releases ALTER COLUMN created_at SET (pg_attver=91620352);
ALTER TABLE ONLY releases ALTER COLUMN updated_at SET (pg_attver=91620352);

CREATE SEQUENCE releases_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE releases_id_seq OWNED BY releases.id;

CREATE TABLE sessions (
    id character varying(255) NOT NULL,
    user_id bigint,
    ip_address character varying(45),
    user_agent text,
    payload text NOT NULL,
    last_activity integer NOT NULL
);
ALTER TABLE ONLY sessions ALTER COLUMN id SET (pg_attver=91281576);
ALTER TABLE ONLY sessions ALTER COLUMN user_id SET (pg_attver=91281576);
ALTER TABLE ONLY sessions ALTER COLUMN ip_address SET (pg_attver=91281576);
ALTER TABLE ONLY sessions ALTER COLUMN user_agent SET (pg_attver=91281576);
ALTER TABLE ONLY sessions ALTER COLUMN payload SET (pg_attver=91281576);
ALTER TABLE ONLY sessions ALTER COLUMN last_activity SET (pg_attver=91281576);

CREATE TABLE team_user (
    id bigint NOT NULL,
    team_id bigint NOT NULL,
    user_id bigint NOT NULL,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY team_user ALTER COLUMN id SET (pg_attver=91521752);
ALTER TABLE ONLY team_user ALTER COLUMN team_id SET (pg_attver=91521752);
ALTER TABLE ONLY team_user ALTER COLUMN user_id SET (pg_attver=91521752);
ALTER TABLE ONLY team_user ALTER COLUMN created_at SET (pg_attver=91521752);
ALTER TABLE ONLY team_user ALTER COLUMN updated_at SET (pg_attver=91521752);

CREATE SEQUENCE team_user_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE team_user_id_seq OWNED BY team_user.id;

CREATE TABLE teams (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    name character varying(255) NOT NULL,
    slug character varying(255) NOT NULL,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);
ALTER TABLE ONLY teams ALTER COLUMN id SET (pg_attver=91495992);
ALTER TABLE ONLY teams ALTER COLUMN organization_id SET (pg_attver=91495992);
ALTER TABLE ONLY teams ALTER COLUMN name SET (pg_attver=91495992);
ALTER TABLE ONLY teams ALTER COLUMN slug SET (pg_attver=91495992);
ALTER TABLE ONLY teams ALTER COLUMN created_at SET (pg_attver=91495992);
ALTER TABLE ONLY teams ALTER COLUMN updated_at SET (pg_attver=91495992);

CREATE SEQUENCE teams_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE teams_id_seq OWNED BY teams.id;

CREATE TABLE users (
    id bigint NOT NULL,
    name character varying(255) NOT NULL,
    email character varying(255) NOT NULL,
    email_verified_at timestamp(0) without time zone,
    password character varying(255) NOT NULL,
    is_owner boolean DEFAULT false NOT NULL,
    remember_token character varying(100),
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone,
    two_factor_secret text,
    two_factor_recovery_codes text,
    two_factor_confirmed_at timestamp(0) without time zone
);
ALTER TABLE ONLY users ALTER COLUMN id SET (pg_attver=91249448);
ALTER TABLE ONLY users ALTER COLUMN name SET (pg_attver=91249448);
ALTER TABLE ONLY users ALTER COLUMN email SET (pg_attver=91249448);
ALTER TABLE ONLY users ALTER COLUMN email_verified_at SET (pg_attver=91249448);
ALTER TABLE ONLY users ALTER COLUMN password SET (pg_attver=91249448);
ALTER TABLE ONLY users ALTER COLUMN is_owner SET (pg_attver=91249448);
ALTER TABLE ONLY users ALTER COLUMN remember_token SET (pg_attver=91249448);
ALTER TABLE ONLY users ALTER COLUMN created_at SET (pg_attver=91249448);
ALTER TABLE ONLY users ALTER COLUMN updated_at SET (pg_attver=91249448);
ALTER TABLE ONLY users ALTER COLUMN two_factor_secret SET (pg_attver=91435280);
ALTER TABLE ONLY users ALTER COLUMN two_factor_recovery_codes SET (pg_attver=91435728);
ALTER TABLE ONLY users ALTER COLUMN two_factor_confirmed_at SET (pg_attver=91436184);

CREATE SEQUENCE users_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE users_id_seq OWNED BY users.id;

ALTER TABLE ONLY alert_rules ALTER COLUMN id SET DEFAULT nextval('alert_rules_id_seq'::regclass);

ALTER TABLE ONLY environments ALTER COLUMN id SET DEFAULT nextval('environments_id_seq'::regclass);

ALTER TABLE ONLY event_tags ALTER COLUMN id SET DEFAULT nextval('event_tags_id_seq'::regclass);

ALTER TABLE ONLY events ALTER COLUMN id SET DEFAULT nextval('events_id_seq'::regclass);

ALTER TABLE ONLY failed_jobs ALTER COLUMN id SET DEFAULT nextval('failed_jobs_id_seq'::regclass);

ALTER TABLE ONLY issue_activity ALTER COLUMN id SET DEFAULT nextval('issue_activity_id_seq'::regclass);

ALTER TABLE ONLY issue_comments ALTER COLUMN id SET DEFAULT nextval('issue_comments_id_seq'::regclass);

ALTER TABLE ONLY issue_signals ALTER COLUMN id SET DEFAULT nextval('issue_signals_id_seq'::regclass);

ALTER TABLE ONLY issues ALTER COLUMN id SET DEFAULT nextval('issues_id_seq'::regclass);

ALTER TABLE ONLY jobs ALTER COLUMN id SET DEFAULT nextval('jobs_id_seq'::regclass);

ALTER TABLE ONLY migrations ALTER COLUMN id SET DEFAULT nextval('migrations_id_seq'::regclass);

ALTER TABLE ONLY notification_channels ALTER COLUMN id SET DEFAULT nextval('notification_channels_id_seq'::regclass);

ALTER TABLE ONLY organization_invitations ALTER COLUMN id SET DEFAULT nextval('organization_invitations_id_seq'::regclass);

ALTER TABLE ONLY organization_user ALTER COLUMN id SET DEFAULT nextval('organization_user_id_seq'::regclass);

ALTER TABLE ONLY organizations ALTER COLUMN id SET DEFAULT nextval('organizations_id_seq'::regclass);

ALTER TABLE ONLY personal_access_tokens ALTER COLUMN id SET DEFAULT nextval('personal_access_tokens_id_seq'::regclass);

ALTER TABLE ONLY project_keys ALTER COLUMN id SET DEFAULT nextval('project_keys_id_seq'::regclass);

ALTER TABLE ONLY projects ALTER COLUMN id SET DEFAULT nextval('projects_id_seq'::regclass);

ALTER TABLE ONLY releases ALTER COLUMN id SET DEFAULT nextval('releases_id_seq'::regclass);

ALTER TABLE ONLY team_user ALTER COLUMN id SET DEFAULT nextval('team_user_id_seq'::regclass);

ALTER TABLE ONLY teams ALTER COLUMN id SET DEFAULT nextval('teams_id_seq'::regclass);

ALTER TABLE ONLY users ALTER COLUMN id SET DEFAULT nextval('users_id_seq'::regclass);

ALTER TABLE ONLY alert_rule_channel
    ADD CONSTRAINT alert_rule_channel_pkey PRIMARY KEY (alert_rule_id, notification_channel_id);

ALTER TABLE ONLY alert_rules
    ADD CONSTRAINT alert_rules_pkey PRIMARY KEY (id);

ALTER TABLE ONLY cache_locks
    ADD CONSTRAINT cache_locks_pkey PRIMARY KEY (key);

ALTER TABLE ONLY cache
    ADD CONSTRAINT cache_pkey PRIMARY KEY (key);

ALTER TABLE ONLY environments
    ADD CONSTRAINT environments_pkey PRIMARY KEY (id);

ALTER TABLE ONLY environments
    ADD CONSTRAINT environments_project_id_name_unique UNIQUE (project_id, name);

ALTER TABLE ONLY event_tags
    ADD CONSTRAINT event_tags_pkey PRIMARY KEY (id);

ALTER TABLE ONLY events
    ADD CONSTRAINT events_pkey PRIMARY KEY (id);

ALTER TABLE ONLY events
    ADD CONSTRAINT events_project_id_event_id_unique UNIQUE (project_id, event_id);

ALTER TABLE ONLY failed_jobs
    ADD CONSTRAINT failed_jobs_pkey PRIMARY KEY (id);

ALTER TABLE ONLY failed_jobs
    ADD CONSTRAINT failed_jobs_uuid_unique UNIQUE (uuid);

ALTER TABLE ONLY issue_activity
    ADD CONSTRAINT issue_activity_pkey PRIMARY KEY (id);

ALTER TABLE ONLY issue_comments
    ADD CONSTRAINT issue_comments_pkey PRIMARY KEY (id);

ALTER TABLE ONLY issue_environments
    ADD CONSTRAINT issue_environments_pkey PRIMARY KEY (issue_id, environment);

ALTER TABLE ONLY issue_hourly_counts
    ADD CONSTRAINT issue_hourly_counts_pkey PRIMARY KEY (issue_id, hour);

ALTER TABLE ONLY issue_releases
    ADD CONSTRAINT issue_releases_pkey PRIMARY KEY (issue_id, release);

ALTER TABLE ONLY issue_signals
    ADD CONSTRAINT issue_signals_pkey PRIMARY KEY (id);

ALTER TABLE ONLY issues
    ADD CONSTRAINT issues_pkey PRIMARY KEY (id);

ALTER TABLE ONLY issues
    ADD CONSTRAINT issues_project_id_fingerprint_unique UNIQUE (project_id, fingerprint);

ALTER TABLE ONLY job_batches
    ADD CONSTRAINT job_batches_pkey PRIMARY KEY (id);

ALTER TABLE ONLY jobs
    ADD CONSTRAINT jobs_pkey PRIMARY KEY (id);

ALTER TABLE ONLY migrations
    ADD CONSTRAINT migrations_pkey PRIMARY KEY (id);

ALTER TABLE ONLY notification_channels
    ADD CONSTRAINT notification_channels_pkey PRIMARY KEY (id);

ALTER TABLE ONLY organization_invitations
    ADD CONSTRAINT organization_invitations_pkey PRIMARY KEY (id);

ALTER TABLE ONLY organization_invitations
    ADD CONSTRAINT organization_invitations_token_hash_unique UNIQUE (token_hash);

ALTER TABLE ONLY organization_user
    ADD CONSTRAINT organization_user_organization_id_user_id_unique UNIQUE (organization_id, user_id);

ALTER TABLE ONLY organization_user
    ADD CONSTRAINT organization_user_pkey PRIMARY KEY (id);

ALTER TABLE ONLY organizations
    ADD CONSTRAINT organizations_pkey PRIMARY KEY (id);

ALTER TABLE ONLY organizations
    ADD CONSTRAINT organizations_slug_unique UNIQUE (slug);

ALTER TABLE ONLY password_reset_tokens
    ADD CONSTRAINT password_reset_tokens_pkey PRIMARY KEY (email);

ALTER TABLE ONLY personal_access_tokens
    ADD CONSTRAINT personal_access_tokens_pkey PRIMARY KEY (id);

ALTER TABLE ONLY personal_access_tokens
    ADD CONSTRAINT personal_access_tokens_token_unique UNIQUE (token);

ALTER TABLE ONLY project_keys
    ADD CONSTRAINT project_keys_pkey PRIMARY KEY (id);

ALTER TABLE ONLY project_keys
    ADD CONSTRAINT project_keys_public_key_unique UNIQUE (public_key);

ALTER TABLE ONLY projects
    ADD CONSTRAINT projects_organization_id_slug_unique UNIQUE (organization_id, slug);

ALTER TABLE ONLY projects
    ADD CONSTRAINT projects_pkey PRIMARY KEY (id);

ALTER TABLE ONLY releases
    ADD CONSTRAINT releases_pkey PRIMARY KEY (id);

ALTER TABLE ONLY releases
    ADD CONSTRAINT releases_project_id_version_unique UNIQUE (project_id, version);

ALTER TABLE ONLY sessions
    ADD CONSTRAINT sessions_pkey PRIMARY KEY (id);

ALTER TABLE ONLY team_user
    ADD CONSTRAINT team_user_pkey PRIMARY KEY (id);

ALTER TABLE ONLY team_user
    ADD CONSTRAINT team_user_team_id_user_id_unique UNIQUE (team_id, user_id);

ALTER TABLE ONLY teams
    ADD CONSTRAINT teams_organization_id_slug_unique UNIQUE (organization_id, slug);

ALTER TABLE ONLY teams
    ADD CONSTRAINT teams_pkey PRIMARY KEY (id);

ALTER TABLE ONLY users
    ADD CONSTRAINT users_email_unique UNIQUE (email);

ALTER TABLE ONLY users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);

CREATE INDEX alert_rules_project_id_is_active_index ON alert_rules USING btree (project_id, is_active);

CREATE INDEX cache_expiration_index ON cache USING btree (expiration);

CREATE INDEX cache_locks_expiration_index ON cache_locks USING btree (expiration);

CREATE INDEX event_tags_event_id_index ON event_tags USING btree (event_id);

CREATE INDEX event_tags_issue_id_key_value_index ON event_tags USING btree (issue_id, key, value);

CREATE INDEX event_tags_project_id_key_value_index ON event_tags USING btree (project_id, key, value);

CREATE INDEX events_issue_id_received_at_index ON events USING btree (issue_id, received_at);

CREATE INDEX events_project_id_environment_index ON events USING btree (project_id, environment);

CREATE INDEX events_project_id_received_at_index ON events USING btree (project_id, received_at);

CREATE INDEX events_project_id_release_index ON events USING btree (project_id, release);

CREATE INDEX events_project_id_user_id_index ON events USING btree (project_id, user_id);

CREATE INDEX failed_jobs_connection_queue_failed_at_index ON failed_jobs USING btree (connection, queue, failed_at);

CREATE INDEX issue_activity_issue_id_created_at_index ON issue_activity USING btree (issue_id, created_at);

CREATE INDEX issue_comments_issue_id_created_at_index ON issue_comments USING btree (issue_id, created_at);

CREATE INDEX issue_environments_project_id_environment_issue_id_index ON issue_environments USING btree (project_id, environment, issue_id);

CREATE INDEX issue_hourly_counts_project_id_hour_index ON issue_hourly_counts USING btree (project_id, hour);

CREATE INDEX issue_releases_project_id_release_issue_id_index ON issue_releases USING btree (project_id, release, issue_id);

CREATE INDEX issue_signals_issue_id_index ON issue_signals USING btree (issue_id);

CREATE INDEX issue_signals_processed_at_id_index ON issue_signals USING btree (processed_at, id);

CREATE INDEX issues_project_id_secondary_hash_index ON issues USING btree (project_id, secondary_hash);

CREATE INDEX issues_project_id_status_last_seen_index ON issues USING btree (project_id, status, last_seen);

CREATE INDEX jobs_queue_index ON jobs USING btree (queue);

CREATE INDEX notification_channels_organization_id_index ON notification_channels USING btree (organization_id);

CREATE INDEX organization_invitations_organization_id_email_index ON organization_invitations USING btree (organization_id, email);

CREATE INDEX organization_user_user_id_index ON organization_user USING btree (user_id);

CREATE INDEX personal_access_tokens_expires_at_index ON personal_access_tokens USING btree (expires_at);

CREATE INDEX personal_access_tokens_tokenable_type_tokenable_id_index ON personal_access_tokens USING btree (tokenable_type, tokenable_id);

CREATE INDEX project_keys_project_id_index ON project_keys USING btree (project_id);

CREATE INDEX project_keys_updated_at_index ON project_keys USING btree (updated_at);

CREATE INDEX sessions_last_activity_index ON sessions USING btree (last_activity);

CREATE INDEX sessions_user_id_index ON sessions USING btree (user_id);

CREATE INDEX team_user_user_id_index ON team_user USING btree (user_id);

ALTER TABLE ONLY alert_rule_channel
    ADD CONSTRAINT alert_rule_channel_alert_rule_id_foreign FOREIGN KEY (alert_rule_id) REFERENCES alert_rules(id) ON DELETE CASCADE;

ALTER TABLE ONLY alert_rule_channel
    ADD CONSTRAINT alert_rule_channel_notification_channel_id_foreign FOREIGN KEY (notification_channel_id) REFERENCES notification_channels(id) ON DELETE CASCADE;

ALTER TABLE ONLY alert_rules
    ADD CONSTRAINT alert_rules_project_id_foreign FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE;

ALTER TABLE ONLY environments
    ADD CONSTRAINT environments_project_id_foreign FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE;

ALTER TABLE ONLY event_tags
    ADD CONSTRAINT event_tags_event_id_foreign FOREIGN KEY (event_id) REFERENCES events(id) ON DELETE CASCADE;

ALTER TABLE ONLY events
    ADD CONSTRAINT events_issue_id_foreign FOREIGN KEY (issue_id) REFERENCES issues(id) ON DELETE CASCADE;

ALTER TABLE ONLY events
    ADD CONSTRAINT events_project_id_foreign FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE;

ALTER TABLE ONLY issue_activity
    ADD CONSTRAINT issue_activity_issue_id_foreign FOREIGN KEY (issue_id) REFERENCES issues(id) ON DELETE CASCADE;

ALTER TABLE ONLY issue_activity
    ADD CONSTRAINT issue_activity_user_id_foreign FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE SET NULL;

ALTER TABLE ONLY issue_comments
    ADD CONSTRAINT issue_comments_issue_id_foreign FOREIGN KEY (issue_id) REFERENCES issues(id) ON DELETE CASCADE;

ALTER TABLE ONLY issue_comments
    ADD CONSTRAINT issue_comments_user_id_foreign FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE SET NULL;

ALTER TABLE ONLY issue_environments
    ADD CONSTRAINT issue_environments_issue_id_foreign FOREIGN KEY (issue_id) REFERENCES issues(id) ON DELETE CASCADE;

ALTER TABLE ONLY issue_hourly_counts
    ADD CONSTRAINT issue_hourly_counts_issue_id_foreign FOREIGN KEY (issue_id) REFERENCES issues(id) ON DELETE CASCADE;

ALTER TABLE ONLY issue_releases
    ADD CONSTRAINT issue_releases_issue_id_foreign FOREIGN KEY (issue_id) REFERENCES issues(id) ON DELETE CASCADE;

ALTER TABLE ONLY issue_signals
    ADD CONSTRAINT issue_signals_alert_rule_id_foreign FOREIGN KEY (alert_rule_id) REFERENCES alert_rules(id) ON DELETE SET NULL;

ALTER TABLE ONLY issue_signals
    ADD CONSTRAINT issue_signals_issue_id_foreign FOREIGN KEY (issue_id) REFERENCES issues(id) ON DELETE CASCADE;

ALTER TABLE ONLY issues
    ADD CONSTRAINT issues_assigned_user_id_foreign FOREIGN KEY (assigned_user_id) REFERENCES users(id) ON DELETE SET NULL;

ALTER TABLE ONLY issues
    ADD CONSTRAINT issues_project_id_foreign FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE;

ALTER TABLE ONLY notification_channels
    ADD CONSTRAINT notification_channels_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES organizations(id) ON DELETE CASCADE;

ALTER TABLE ONLY organization_invitations
    ADD CONSTRAINT organization_invitations_invited_by_user_id_foreign FOREIGN KEY (invited_by_user_id) REFERENCES users(id) ON DELETE SET NULL;

ALTER TABLE ONLY organization_invitations
    ADD CONSTRAINT organization_invitations_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES organizations(id) ON DELETE CASCADE;

ALTER TABLE ONLY organization_user
    ADD CONSTRAINT organization_user_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES organizations(id) ON DELETE CASCADE;

ALTER TABLE ONLY organization_user
    ADD CONSTRAINT organization_user_user_id_foreign FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE;

ALTER TABLE ONLY project_keys
    ADD CONSTRAINT project_keys_project_id_foreign FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE;

ALTER TABLE ONLY projects
    ADD CONSTRAINT projects_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES organizations(id) ON DELETE CASCADE;

ALTER TABLE ONLY projects
    ADD CONSTRAINT projects_team_id_foreign FOREIGN KEY (team_id) REFERENCES teams(id) ON DELETE SET NULL;

ALTER TABLE ONLY releases
    ADD CONSTRAINT releases_project_id_foreign FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE;

ALTER TABLE ONLY team_user
    ADD CONSTRAINT team_user_team_id_foreign FOREIGN KEY (team_id) REFERENCES teams(id) ON DELETE CASCADE;

ALTER TABLE ONLY team_user
    ADD CONSTRAINT team_user_user_id_foreign FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE;

ALTER TABLE ONLY teams
    ADD CONSTRAINT teams_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES organizations(id) ON DELETE CASCADE;

