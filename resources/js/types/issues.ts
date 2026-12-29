import type { Member } from './members';

export type Level =
    'fatal' | 'critical' | 'error' | 'warning' | 'info' | 'debug';
export type IssueStatus = 'unresolved' | 'resolved' | 'muted';

/**
 * The event that ends a mute. `worse`: 60 minutes have 10 times the events of
 * the busiest hour before the mute, and at least 50 events. `events`: this
 * many events came after the mute.
 */
export type MuteCondition = 'worse' | 'events';

/** Why a muted issue came back by itself. `date`: the time of the mute ended. */
export type MuteEnded = {
    condition: MuteCondition | 'date';
    /**
     * The events in 60 minutes for `worse`, else the events after the mute. A
     * mute with a time from an old version has no count.
     */
    count?: number;
    /** The events of the busiest hour before the mute, for `worse`. */
    usual?: number;
    muted_at?: string;
};

/** The errors of a project that a person discarded. */
export type DiscardedTotals = { groups: number; events: number };

/** The choices of the issue list filters: the `filters_options` prop. */
export type FilterOptions = { environments: string[]; releases: string[] };

/** The number of issues in each status: the `statusCounts` prop. */
export type StatusCounts = Record<IssueStatus, number>;

export type IssueRow = {
    id: number;
    /** The short id, for example `MOTH-48213`. */
    short_id: string;
    title: string;
    culprit: string | null;
    level: Level;
    status: IssueStatus;
    is_regression: boolean;
    regressed_at: string | null;
    /** The release of the event that opened the issue again. The event can have none. */
    regressed_in_release: string | null;
    // The old state that a bulk Undo sends back.
    resolved_in_release: string | null;
    resolved_in_next_release: boolean;
    muted_until: string | null;
    mute_condition: MuteCondition | null;
    /** The count of `mute_condition` that ends the mute. */
    mute_count: number | null;
    times_seen: number;
    /** The events of `times_seen` that only count. `users_seen` does not have their users. */
    times_sampled: number;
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
    /** The link to the file on GitHub. The server builds it. Null with no link. */
    source_url: string | null;
    /** `commit` or `branch`: what the link opens. Null with no link. */
    source_ref: 'commit' | 'branch' | null;
    /**
     * True when the server did not read the source map of the frame, because
     * the maps of the event are over the limit of one event.
     */
    source_map_skipped?: boolean;
    /**
     * True for a frame of an inline script. Its file is the URL of the page
     * that has the script.
     */
    inline_script?: boolean;
};

export type ExceptionValue = {
    type: string | null;
    value: string | null;
    module: string | null;
    mechanism: Record<string, unknown> | null;
    frames: Frame[];
    /**
     * The minified frames, most recent first, when the server applied an
     * uploaded source map. Null with no source map.
     */
    raw_frames?: Frame[] | null;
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
    /** The short id, for example `MOTH-48213`. */
    short_id: string;
    project_id: number;
    title: string;
    culprit: string | null;
    level: Level;
    platform: string | null;
    status: IssueStatus;
    is_regression: boolean;
    regressed_at: string | null;
    /** The release of the event that opened the issue again. The event can have none. */
    regressed_in_release: string | null;
    resolved_at: string | null;
    resolved_in_release: string | null;
    // True: resolved_in_release is the latest release at the resolve, and
    // the fix ships in a later release.
    resolved_in_next_release: boolean;
    muted_until: string | null;
    mute_condition: MuteCondition | null;
    /** The count of `mute_condition` that ends the mute. */
    mute_count: number | null;
    /** The events after the mute, for `events`. */
    mute_progress: number | null;
    /** Null when a person changed the status after the issue came back. */
    mute_ended: MuteEnded | null;
    first_seen: string;
    last_seen: string;
    times_seen: number;
    /** The events of `times_seen` that only count: their details are not stored. */
    times_sampled: number;
    users_seen: number;
    first_release: string | null;
    last_release: string | null;
    assignee: Member | null;
};

/** The values that change with each new event. The issue page polls them. */
export type IssueCounts = Pick<
    IssueSummary,
    'times_seen' | 'times_sampled' | 'users_seen' | 'last_seen'
>;

/**
 * The browser, the system and the device of the visitor, for example
 * "Chrome 143", "iOS 18.2" and "iPhone". The server reads them from the user
 * agent. A value that the user agent does not tell is null.
 */
export type EventClient = {
    browser: string | null;
    os: string | null;
    device: string | null;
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
    /** The values of a very large event that the server does not send. Absent when it sends all. */
    omitted_values?: number;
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
    client: EventClient;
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
    /** The number of tag keys that `tags` does not have. Absent when it has each key. */
    omitted_tags?: number;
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

/** A ticket of the issue in an outside tracker, for example GitHub. */
export type IssueTicket = {
    id: number;
    /** `github`. */
    provider: string;
    /** For example `acme/shop#57`. */
    external_key: string;
    /** The `https` URL of the ticket. */
    url: string;
    title: string;
    /** True for a ticket that a member linked by URL. */
    linked: boolean;
    created_at: string | null;
};

/**
 * A commit whose message names the issue in a fix reference. The message
 * and the login come from GitHub: show them as text only.
 */
export type CommitReference = {
    sha: string;
    short_sha: string;
    /** `owner/name`. */
    repository: string;
    /** The commit on GitHub. The server builds it from the repository link. */
    url: string;
    /** The first line of the message. */
    message: string;
    author_login: string | null;
    /** `push`, `pull_request` or `deploy_scan`. */
    source: string;
    pull_request_number: number | null;
    /** The release that holds the commit, from a deploy scan. */
    release: string | null;
    created_at: string | null;
};

/** One item of the "Create ticket" menu. */
export type TicketProviderItem = {
    provider: string;
    /** For example "GitHub issue". */
    label: string;
    /** The repository, for example `acme/shop`, or null. */
    target: string | null;
    available: boolean;
    /** Why the provider cannot create a ticket now. */
    reason: string | null;
};

/** The deferred `ticketProviders` prop of the issue page. */
export type TicketProviders = {
    providers: TicketProviderItem[];
    /** The text of a new ticket. */
    draft: { title: string; body: string };
    /** True for an owner or an admin, who can connect a provider. */
    can_connect: boolean;
};

/** Why a commit is a suspect. */
export type SuspectReason = {
    /** `release_diff`: the commit changed the file in the release. `blame`: the commit changed the line last. */
    kind: 'release_diff' | 'blame';
    path: string;
    line: number | null;
    release: string | null;
};

/** One suspect commit. Each text comes from GitHub: show it as text only. */
export type SuspectCommit = {
    sha: string;
    short_sha: string;
    /** The commit on GitHub. The server builds it from the repository link. */
    url: string;
    repository: string;
    message: string;
    author_name: string;
    author_login: string | null;
    committed_at: string | null;
    file_path: string;
    line: number | null;
    reasons: SuspectReason[];
};

export type SuspectStatus =
    | 'unchecked'
    | 'queued'
    | 'found'
    | 'none'
    | 'no_commit'
    | 'no_frames'
    | 'no_repository'
    | 'no_access'
    | 'no_installation'
    | 'skipped'
    | 'failed';

/** The deferred prop `suspectCommits`. Null when the viewer sees no card. */
export type SuspectCommits = {
    status: SuspectStatus;
    /** The text of the card for a state with no commit. Null for `found`. */
    message: string | null;
    checked_at: string | null;
    commits: SuspectCommit[];
    /** Whether the card shows the button that starts a new lookup. */
    can_refresh: boolean;
};
