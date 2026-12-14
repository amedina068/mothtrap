export type ReleaseRow = {
    id: number;
    version: string;
    created_at: string | null;
    first_event: string | null;
    last_event: string | null;
    events: number;
    new_issues: number;
};
