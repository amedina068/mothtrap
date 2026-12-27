import { router } from '@inertiajs/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
    issueNeighbors,
    lastIssueList,
    reloadStaleHistory,
    rememberDelete,
    rememberIssueList,
    rememberIssueOrder,
    watchIssueList,
} from '@/lib/issue-history';

describe('the last issue list', () => {
    beforeEach(() => window.sessionStorage.clear());

    it('keeps one list for each project', () => {
        rememberIssueList(1, 'status=all&page=2');
        rememberIssueList(2, '');

        expect(lastIssueList(1)).toBe('status=all&page=2');
        expect(lastIssueList(2)).toBe('');
        expect(lastIssueList(3)).toBe('');
    });
});

describe('the order of the last issue list', () => {
    beforeEach(() => window.sessionStorage.clear());

    it('gives the issues before and after an issue', () => {
        rememberIssueOrder(1, [30, 10, 20]);

        expect(issueNeighbors(1, 10)).toEqual({ previous: 30, next: 20 });
        expect(issueNeighbors(1, 30)).toEqual({ previous: null, next: 10 });
        expect(issueNeighbors(1, 20)).toEqual({ previous: 10, next: null });
    });

    it('gives null for an issue that the list did not have', () => {
        expect(issueNeighbors(1, 10)).toBeNull();
        rememberIssueOrder(1, [30]);
        expect(issueNeighbors(1, 10)).toBeNull();
        expect(issueNeighbors(2, 30)).toBeNull();
        window.sessionStorage.setItem('mothtrap:issue-order:1', '{broken');
        expect(issueNeighbors(1, 30)).toBeNull();
    });

    it('reads the rows of each issue list, and of no other page', () => {
        const listeners: ((event: unknown) => void)[] = [];
        const on = vi.spyOn(router, 'on').mockImplementation(((
            _name: string,
            listener: (event: unknown) => void,
        ) => {
            listeners.push(listener);

            return () => undefined;
        }) as unknown as typeof router.on);
        const show = (component: string, ids: number[]) =>
            listeners.forEach((listener) =>
                listener({
                    detail: {
                        page: {
                            component,
                            props: {
                                project: { id: 4 },
                                issues: { data: ids.map((id) => ({ id })) },
                            },
                        },
                    },
                }),
            );

        watchIssueList();
        show('issues/Index', [1, 2]);
        show('issues/Show', [9]);

        expect(issueNeighbors(4, 1)).toEqual({ previous: null, next: 2 });
        expect(issueNeighbors(4, 9)).toBeNull();
        on.mockRestore();
    });
});

describe('reloadStaleHistory', () => {
    const reload = vi.fn();
    const inertia = vi.fn();
    let stop: () => void;

    beforeEach(() => {
        window.sessionStorage.clear();
        reload.mockClear();
        inertia.mockClear();
        vi.stubGlobal('location', { ...window.location, reload });
        stop = reloadStaleHistory();
        window.addEventListener('popstate', inertia);
    });

    afterEach(() => {
        stop();
        window.removeEventListener('popstate', inertia);
        vi.unstubAllGlobals();
    });

    function back(page: unknown): void {
        window.dispatchEvent(
            new PopStateEvent('popstate', { state: page && { page } }),
        );
    }

    it('loads a plain page again after a delete', () => {
        rememberDelete();
        back({ component: 'issues/Show' });

        expect(reload).toHaveBeenCalledOnce();
        expect(inertia).not.toHaveBeenCalled();
    });

    it('leaves the history to Inertia in the other cases', () => {
        back({ component: 'issues/Show' });
        rememberDelete();
        // The server cleared the key of an encrypted page.
        back(new ArrayBuffer(8));
        // A link to a part of the page has no state.
        back(null);

        expect(reload).not.toHaveBeenCalled();
        expect(inertia).toHaveBeenCalledTimes(3);
    });
});
