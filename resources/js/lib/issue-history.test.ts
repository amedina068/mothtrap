import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
    lastIssueList,
    reloadStaleHistory,
    rememberDelete,
    rememberIssueList,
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
