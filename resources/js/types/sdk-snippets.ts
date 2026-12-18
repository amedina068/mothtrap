// The shape of resources/data/sdk-snippets.json after App\Support\SdkSnippets
// replaced the placeholders with the values of a project.

export type SdkStep = {
    title: string;
    language: string;
    code: string;
};

export type SdkSnippet = {
    id: string;
    label: string;
    package: string;
    note?: string;
    steps: SdkStep[];
};

// A group has snippets, or child groups. The group "legacy" holds the
// Sentry group and the Rollbar group.
export type SdkGroup = {
    id: string;
    label: string;
    summary: string;
    snippets: SdkSnippet[];
    groups: SdkGroup[];
};

export type TestEvent = {
    title: string;
    description: string;
    language: string;
    code: string;
};

// The setup page gets no server key and no Rollbar token here. The server
// key and the server token never reach this page. The Rollbar browser
// token is the client_token prop.
export type ProjectConnection = {
    rustybar: {
        // APP_URL with no slash at the end: MOTHTRAP_URL of the SDKs.
        url: string;
        // Null when the project has no active browser key.
        browser_key: string | null;
    };
    // Null when the project has no Sentry key. A new project has none.
    dsn: string | null;
    rollbar: {
        // For rollbar-php, rollbar-laravel and pyrollbar: <app url>/api/1/
        endpoint: string;
        // For rollbar.js: <app url>/api/1/item/
        item_url: string;
    };
};

export type FirstEvent = {
    issue_id: number;
    issue_url: string;
    title: string | null;
    // UTC, for example "2026-12-11 10:00:00".
    received_at: string;
};
