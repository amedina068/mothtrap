/**
 * What the tab remembers for the delete of an issue: the filters of the last
 * issue list, and that a delete ran. A private window can refuse the
 * storage. The delete then goes to the list with no filters.
 */
const DELETED_KEY = 'mothtrap:issue-deleted';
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
