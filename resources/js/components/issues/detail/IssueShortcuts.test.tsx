import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { IssueShortcuts } from '@/components/issues/detail/IssueShortcuts';
import { rememberIssueOrder } from '@/lib/issue-history';
import { resetInertiaMock, router } from '@/test/inertia-mock';
import type { IssueSummary } from '@/types/issues';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

const issue = { id: 7, project_id: 2, status: 'unresolved' } as IssueSummary;

function press(key: string): void {
    fireEvent.keyDown(document.body, { key });
}

function helpKeys(): (string | null)[] {
    press('?');

    return within(screen.getByRole('dialog', { name: 'Keyboard shortcuts' }))
        .getAllByRole('term')
        .map((term) => term.textContent);
}

describe('IssueShortcuts', () => {
    beforeEach(() => {
        resetInertiaMock();
        window.sessionStorage.clear();
    });

    it('goes to the next and the previous issue of the last list', () => {
        rememberIssueOrder(2, [5, 7, 9]);
        render(<IssueShortcuts issue={issue} canUpdate />);

        expect(
            screen.getByRole('link', { name: 'Next issue' }),
        ).toHaveAttribute('href', '/projects/2/issues/9');
        press('j');
        expect(router.visit).toHaveBeenLastCalledWith('/projects/2/issues/9');
        press('k');
        expect(router.visit).toHaveBeenLastCalledWith('/projects/2/issues/5');
    });

    it('stops at the end of the list', () => {
        rememberIssueOrder(2, [5, 7]);
        render(<IssueShortcuts issue={issue} canUpdate />);
        press('j');

        expect(router.visit).not.toHaveBeenCalled();
        expect(
            screen.getByRole('button', { name: 'Next issue' }),
        ).toHaveAttribute('aria-disabled', 'true');
    });

    it('has no steps with no list, and lists only the keys that work', () => {
        render(<IssueShortcuts issue={issue} canUpdate />);

        expect(screen.queryByLabelText('Next issue')).toBeNull();
        expect(helpKeys()).toEqual(['e', 'm', 'a', '?']);
    });

    it('lists no action for a member who can only read', () => {
        rememberIssueOrder(2, [7, 9]);
        render(<IssueShortcuts issue={issue} canUpdate={false} />);

        expect(helpKeys()).toEqual(['j', 'k', '?']);
    });
});
