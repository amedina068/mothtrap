import type { InertiaLinkProps } from '@inertiajs/react';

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

/** The meta of the issue list: the facts that tell why it has no issue. */
export type IssueListNotes = {
    /** The percent of the old events in the search, while a job adds them. */
    indexing?: number;
    /** For an empty list: the issues that match in another status. */
    elsewhere?: number;
    /**
     * For an empty list of a search by user, when no error of the project
     * has one: the documentation that tells how to send the user.
     */
    user_setup?: string;
};

/**
 * The visit options of a link or a `router.get` call that changes a list in
 * place, for example `only: ['issues']` with `preserveState`.
 */
export type ListVisit = Pick<
    InertiaLinkProps,
    | 'only'
    | 'preserveState'
    | 'preserveScroll'
    | 'replace'
    | 'onStart'
    | 'onFinish'
    | 'onSuccess'
    | 'onHttpException'
    | 'onNetworkError'
>;
