export type ProjectRef = { id: number; name: string };

export type Workspace = {
    organization: { id: number; name: string; role: string | null };
    projects: { id: number; name: string; platform: string | null }[];
    project: { id: number; name: string; platform: string | null } | null;
};

/** One choice of the platform field. */
export type PlatformOption = { value: string; label: string };

/** The fields that the new project page and the settings page share. */
export type GeneralValues = { name: string; platform: string };

/** The `project` prop of the project settings page. */
export type ProjectSettings = {
    id: number;
    name: string;
    slug: string;
    platform: string | null;
    event_retention_days: number;
    rate_limit_per_minute: number | null;
    scrub_defaults: boolean;
    scrub_rules: string[];
    grouping_version: number;
};

/** An environment of a project, from the `environments` prop. */
export type ProjectEnvironment = {
    id: number;
    name: string;
    is_hidden: boolean;
};

/** A key of the `keys` prop of the project keys page. */
export type ProjectKey = {
    id: number;
    name: string;
    // The stored kind of a Mothtrap key keeps the name of v0.4.0.
    kind: 'rustybar' | 'sentry' | 'rollbar';
    /**
     * The hint of a server key (the database holds only its digest), or the
     * masked value of a post_server_item token. See `masked`.
     */
    public_key: string;
    /** True for a server key and a post_server_item token. The page always masks them. */
    masked: boolean;
    scope:
        'server' | 'browser' | 'post_server_item' | 'post_client_item' | null;
    is_active: boolean;
    rate_limit_per_minute: number | null;
    last_used_at: string | null;
    created_at: string | null;
    dsn: string | null;
    /**
     * The time of the last request with this server key from a browser page.
     * Null for each other key, and after a rotate.
     */
    browser_used_at: string | null;
    /**
     * The allowed origins of a Mothtrap browser key. An empty list allows each
     * origin. Null for each other key.
     */
    allowed_origins: string[] | null;
};

/**
 * The `server_token` flash of a create or a rotate of a server key, or of a
 * create, rotate or reveal of a server token. It shows one time.
 */
export type ServerToken = { id: number; name: string; value: string };

/** A row action of a project key that sends a request. */
export type KeyAction = 'toggle' | 'reveal';

/** The last use of one legacy protocol (Sentry or Rollbar) in a project. */
export type LegacyProtocolUse = {
    protocol: 'sentry' | 'rollbar';
    label: string;
    /** ISO 8601 in UTC. */
    last_used_at: string;
};

/**
 * The notice of a project that sent Sentry or Rollbar payloads in the last
 * 7 days. The shared prop `legacy_notice` holds it on a project page.
 */
export type LegacyNotice = {
    project_id: number;
    protocols: LegacyProtocolUse[];
    migrate_url: string;
};

/** The repository link of a project, from the `repository` prop. */
export type RepositoryLink = {
    web_url: string;
    owner: string;
    name: string;
    default_branch: string;
    source_root: string | null;
    strip_prefixes: string[];
    /** The GitHub id of the repository, when the picker set the link. */
    github_repository_id?: number | null;
    github_installation_id?: number | null;
    /** True when the GitHub installation lost the repository. */
    access_lost?: boolean;
};

/** One repository of a GitHub installation, for the repository picker. */
export type GithubRepository = {
    id: number;
    owner: string;
    name: string;
    full_name: string;
    default_branch: string;
    private: boolean;
};

/** The repositories of the GitHub installations of the organization. */
export type GithubRepositories = {
    installations: {
        id: number;
        account_login: string;
        web_url: string;
        repositories: GithubRepository[];
        /** The error text when GitHub did not list the repositories. */
        error: string | null;
    }[];
};

/** One in-app frame of the latest event, with its code link. */
export type RepositoryPreviewFrame = {
    path: string | null;
    lineno: number | null;
    source_url: string | null;
    source_ref: 'commit' | 'branch' | null;
};

/**
 * The state of the two paths of resolve by commit: the webhook of the
 * GitHub App and the deploy scan. Null when the GitHub App cannot read the
 * linked repository.
 */
export type ResolveByCommitState = {
    webhook_active: boolean;
    last_webhook_at: string | null;
    last_deploy_at: string | null;
    last_deploy_environment: string | null;
    /** The state of the scan of the last deploy, for example `done`. */
    last_deploy_status: string | null;
    /** The text of Mothtrap about the scan, for example why it did not run. */
    last_deploy_detail: string | null;
};

/** The deferred `repository` prop of the project settings page. */
export type RepositorySettings = {
    link: RepositoryLink | null;
    resolve?: ResolveByCommitState | null;
    preview: {
        event_id: string;
        release: string | null;
        frames: RepositoryPreviewFrame[];
    } | null;
};
