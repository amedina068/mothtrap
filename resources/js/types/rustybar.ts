export type Level = 'fatal' | 'error' | 'warning' | 'info' | 'debug';
export type IssueStatus = 'unresolved' | 'resolved' | 'muted';

export type Workspace = {
    organization: { id: number; name: string; role: string | null };
    projects: { id: number; name: string; platform: string | null }[];
    project: { id: number; name: string; platform: string | null } | null;
};

export type ProjectRef = { id: number; name: string };

export type Member = { id: number; name: string };

/** The meta of every list. A key with no value is null. A cursor is opaque. */
export type PageMeta = {
    per_page: number;
    total: number | null;
    next_cursor: string | null;
    prev_cursor: string | null;
    from: number | null;
    to: number | null;
};

export type Page<T> = {
    data: T[];
    meta: PageMeta;
};

export type IssueRow = {
    id: number;
    title: string;
    culprit: string | null;
    level: Level;
    status: IssueStatus;
    is_regression: boolean;
    times_seen: number;
    users_seen: number;
    first_seen: string;
    last_seen: string;
    assignee: { id: number; name: string } | null;
    sparkline: number[];
};

export type Frame = {
    filename: string | null;
    abs_path: string | null;
    module: string | null;
    function: string | null;
    lineno: number | null;
    colno: number | null;
    in_app: boolean;
    pre_context: string[];
    context_line: string | null;
    post_context: string[];
    vars: Record<string, unknown> | null;
};

export type ExceptionValue = {
    type: string | null;
    value: string | null;
    module: string | null;
    mechanism: Record<string, unknown> | null;
    frames: Frame[];
};

export type Breadcrumb = {
    timestamp: string | null;
    type: string;
    category: string | null;
    message: string | null;
    level: string;
    data: Record<string, unknown> | null;
};

export type TagSummary = {
    key: string;
    total: number;
    values: { value: string; count: number; share: number }[];
};

export type IssueSummary = {
    id: number;
    project_id: number;
    title: string;
    culprit: string | null;
    level: Level;
    platform: string | null;
    status: IssueStatus;
    is_regression: boolean;
    regressed_at: string | null;
    resolved_at: string | null;
    resolved_in_release: string | null;
    muted_until: string | null;
    first_seen: string;
    last_seen: string;
    times_seen: number;
    users_seen: number;
    first_release: string | null;
    last_release: string | null;
    assignee: Member | null;
};

export type EventSummary = {
    id: number;
    event_id: string;
    received_at: string;
    occurred_at: string | null;
    environment: string | null;
    release: string | null;
    level: Level;
    platform: string | null;
    user_id: string | null;
    payload_size: number;
    message: string | null;
    message_template: string | null;
    transaction: string | null;
    server_name: string | null;
    logger: string | null;
    dist: string | null;
    fingerprint: string[] | null;
    tags: Record<string, string>;
    extra: Record<string, unknown> | null;
    modules: Record<string, string> | null;
    sdk: { name?: string; version?: string } | null;
    source: { protocol?: string; endpoint?: string } | null;
};

export type RequestInfo = {
    method: string | null;
    url: string | null;
    query_string: string | null;
    query: [string, string][];
    headers: Record<string, string>;
    cookies: Record<string, string>;
    data: unknown;
    env: Record<string, string>;
};

export type LaravelInfo = {
    kind: 'route' | 'queue_job' | 'command' | null;
    route: Record<string, string> | null;
    queue_job: Record<string, string | number> | null;
    command: Record<string, unknown> | null;
    versions: {
        laravel: string | null;
        php: string | null;
        sdk: string | null;
    };
};

export type IssueDetail = {
    issue: IssueSummary;
    event: EventSummary | null;
    navigation: {
        older: string | null;
        newer: string | null;
        oldest: string | null;
        latest: string | null;
    } | null;
    exceptions: ExceptionValue[];
    breadcrumbs: Breadcrumb[];
    tags: TagSummary[];
    user: Record<string, unknown> | null;
    request: RequestInfo | null;
    contexts: Record<string, Record<string, unknown>>;
    laravel: LaravelInfo | null;
};

export type ChartPoint = { time: string; count: number };

export type ActivityItem = {
    key: string;
    type: string;
    user: string | null;
    body: string | null;
    data: Record<string, unknown> | null;
    created_at: string;
};
