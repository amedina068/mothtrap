// The shape of resources/data/sdk-snippets.json after App\Support\SdkSnippets
// replaced the placeholders with the values of a project.

export type SdkStep = {
    // Text with code between backticks.
    title: string;
    language: string;
    code: string;
    // The code for another kind of file, in place of `code`.
    other?: { title: string; code: string };
    // The app starts the SDK with the code of this step.
    starts_sdk?: boolean;
    // The optional steps are the last ones.
    optional: boolean;
};

export type SdkSnippet = {
    id: string;
    label: string;
    package: string;
    note?: string;
    steps: SdkStep[];
};

// A group has snippets, or child groups.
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

// The setup page gets no server key here. The server key never reaches
// this page.
export type ProjectConnection = {
    mothtrap: {
        // APP_URL with no slash at the end: MOTHTRAP_URL of the SDKs.
        url: string;
        // Null when the project has no active browser key.
        browser_key: string | null;
    };
};

export type FirstEvent = {
    issue_id: number;
    issue_url: string;
    title: string | null;
    // UTC, for example "2026-12-11 10:00:00".
    received_at: string;
};
