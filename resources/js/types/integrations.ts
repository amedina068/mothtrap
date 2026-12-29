/** The GitHub App of the instance on one GitHub host. It holds no secret. */
export type GithubAppRow = {
    id: number;
    web_url: string;
    host: string;
    slug: string;
    html_url: string;
    owner_login: string;
    owner_type: 'User' | 'Organization';
    is_enterprise: boolean;
    webhook_active: boolean;
    last_webhook_at: string | null;
    /** False when APP_KEY or the private key cannot be read. */
    readable: boolean;
};

/** A GitHub installation that the organization connected. */
export type GithubInstallationRow = {
    id: number;
    app_id: number;
    account_login: string;
    account_type: 'User' | 'Organization';
    repository_selection: 'all' | 'selected';
    state: 'active' | 'suspended' | 'removed';
    settings_url: string;
};

export type GithubIntegration = {
    apps: GithubAppRow[];
    installations: GithubInstallationRow[];
    /** False when GitHub cannot send webhooks to APP_URL. */
    reachable: boolean;
    default_name: string;
    /** APP_URL. GitHub sends the browser back to this address. */
    return_url: string;
    /** The projects of the organization. */
    projects: {
        total: number;
        /** The projects with a repository from the GitHub App. */
        linked: number;
        /** The first project with no such repository. */
        next: { id: number; name: string } | null;
    };
};

/**
 * The `github_notice` flash: why a step on GitHub did not finish, and what to
 * do.
 */
export type GithubNotice = {
    variant: 'info' | 'destructive';
    title: string;
    detail: string;
};

/** One permission that the manifest asks for. */
export type GithubPermission = {
    name: string;
    access: string;
    reason: string;
};

/** A team of the Linear workspace. */
export type LinearTeam = {
    id: string;
    key: string;
    name: string;
};

/**
 * The Linear connection of the organization. It holds no secret: the key
 * shows as its last 4 characters only.
 */
export type LinearIntegration = {
    workspace: string;
    url_key: string;
    /** The person who made the key. Linear shows this person as the author. */
    viewer_name: string;
    key_last4: string;
    default_team_id: string | null;
    teams: LinearTeam[];
    /** Set when Linear refused the key, or when APP_KEY cannot read it. */
    last_error: string | null;
    connected_at: string | null;
};

/** A team of the Shortcut workspace. */
export type ShortcutTeam = {
    id: string;
    name: string;
};

/**
 * The Shortcut connection of the organization. It holds no secret: the token
 * shows as its last 4 characters only.
 */
export type ShortcutIntegration = {
    workspace: string;
    /** The person who made the token. Shortcut shows this person as the requester. */
    member_name: string;
    token_last4: string;
    /** Null when a new story has no team. */
    default_team_id: string | null;
    teams: ShortcutTeam[];
    /** Set when Shortcut refused the token, or when APP_KEY cannot read it. */
    last_error: string | null;
    connected_at: string | null;
};

/** A project of the Jira site. */
export type JiraProject = {
    id: string;
    key: string;
    name: string;
};

/**
 * The Jira connection of the organization. It holds no secret: the token
 * shows as its last 4 characters only.
 */
export type JiraIntegration = {
    /** The host of the site, for example "acme.atlassian.net". */
    site: string;
    /** The person who made the token. Jira shows this person as the reporter. */
    member_name: string;
    token_last4: string;
    /** Null until an admin picks a project. */
    project_id: string | null;
    projects: JiraProject[];
    issue_type_id: string | null;
    /** The types of the saved project. */
    issue_types: { id: string; name: string }[];
    /** Set when Jira refused the token, or when APP_KEY cannot read it. */
    last_error: string | null;
    connected_at: string | null;
};
