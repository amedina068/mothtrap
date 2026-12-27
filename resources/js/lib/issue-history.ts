import { router } from '@inertiajs/react';

/**
 * What the tab remembers about the issue list: its last filters and rows,
 * and that a delete ran. A private window can refuse the storage. A delete
 * then goes to the list with no filters.
 */
const DELETED_KEY = 'mothtrap:issue-deleted';
const orderKey = (projectId: number) => `mothtrap:issue-order:${projectId}`;
const listKey = (projectId: number) => `mothtrap:issue-list:${projectId}`;

/** Keeps the query string of the list that the user sees. */
export function rememberIssueList(projectId: number, query: string): void {
    try {
        window.sessionStorage.setItem(listKey(projectId), query);
    } catch {
        // The delete still works.
    }
}

export function lastIssueList(projectId: number): string {
    try {
        return window.sessionStorage.getItem(listKey(projectId)) ?? '';
    } catch {
        return '';
    }
}

/**
 * Keeps the ids of the rows that the user saw last, in their order. The
 * issue page uses them for "Next issue" and "Previous issue".
 */
export function rememberIssueOrder(projectId: number, ids: number[]): void {
    try {
        window.sessionStorage.setItem(orderKey(projectId), JSON.stringify(ids));
    } catch {
        // The issue page then has no next and no previous issue.
    }
}

export type IssueNeighbors = { previous: number | null; next: number | null };

/**
 * The issues before and after this one in the last list, or null when the
 * list did not have the issue, for example after a click in an email.
 */
export function issueNeighbors(
    projectId: number,
    issueId: number,
): IssueNeighbors | null {
    let ids: unknown;

    try {
        ids = JSON.parse(
            window.sessionStorage.getItem(orderKey(projectId)) ?? '[]',
        );
    } catch {
        return null;
    }

    const at = Array.isArray(ids) ? ids.indexOf(issueId) : -1;

    if (!Array.isArray(ids) || at < 0) {
        return null;
    }

    const id = (value: unknown) => (typeof value === 'number' ? value : null);

    return { previous: id(ids[at - 1]), next: id(ids[at + 1]) };
}

type ListPage = {
    component: string;
    props: {
        project?: { id?: number };
        issues?: { data?: { id: number }[] };
    };
};

/** Remembers the rows each time that the issue list shows new rows. */
export function watchIssueList(): () => void {
    const remember = (page: unknown) => {
        const { component, props } = page as ListPage;

        if (component === 'issues/Index' && props.project?.id) {
            rememberIssueOrder(
                props.project.id,
                (props.issues?.data ?? []).map((row) => row.id),
            );
        }
    };
    const stops = [
        router.on('navigate', (event) => remember(event.detail.page)),
        // A filter or a poll replaces the page and does not navigate.
        router.on('success', (event) => remember(event.detail.page)),
    ];

    return () => stops.forEach((stop) => stop());
}

/** Call it after a delete, for `reloadStaleHistory`. */
export function rememberDelete(): void {
    try {
        window.sessionStorage.setItem(DELETED_KEY, '1');
    } catch {
        // Back can then show the old page on a site with no HTTPS.
    }
}

function deletedInThisTab(): boolean {
    try {
        return window.sessionStorage.getItem(DELETED_KEY) !== null;
    } catch {
        return false;
    }
}

/**
 * After a delete, Back must not show the deleted issue. The server clears
 * the encrypted history of Inertia, so Back asks the server for the page.
 * With no HTTPS, the browser cannot encrypt the history, and Inertia shows
 * the old page. Then this listener loads the page again. It must start
 * before Inertia, so it gets the event first.
 */
export function reloadStaleHistory(): () => void {
    const onPopState = (event: PopStateEvent) => {
        const page: unknown = event.state?.page;

        if (!page || page instanceof ArrayBuffer || !deletedInThisTab()) {
            return;
        }

        event.stopImmediatePropagation();
        window.location.reload();
    };

    window.addEventListener('popstate', onPopState);

    return () => window.removeEventListener('popstate', onPopState);
}
