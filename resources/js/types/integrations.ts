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
};
