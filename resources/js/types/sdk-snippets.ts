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

export type SdkGroup = {
    id: string;
    label: string;
    summary: string;
    snippets: SdkSnippet[];
};

export type TestEvent = {
    title: string;
    description: string;
    language: string;
    code: string;
};

// The setup page gets no Rollbar token here. The server token never
// reaches this page, and the browser token is the client_token prop.
export type ProjectConnection = {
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
