import {
    fireEvent,
    render,
    screen,
    waitFor,
    within,
} from '@testing-library/react';
import { toast } from 'sonner';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { IssueShortcuts } from '@/components/issues/detail/IssueShortcuts';
import { rememberIssueOrder } from '@/lib/issue-history';
import { resetInertiaMock, router } from '@/test/inertia-mock';
import type { IssueSummary } from '@/types/issues';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));
vi.mock('sonner', () => ({ toast: vi.fn() }));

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
        vi.mocked(toast).mockClear();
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

    it.each([
        ['j', 'Next issue', [5, 7], 'Last issue of this page.'],
        ['k', 'Previous issue', [7, 9], 'First issue of this page.'],
    ])('says that %s has no more issue', (key, name, order, message) => {
        rememberIssueOrder(2, order);
        render(<IssueShortcuts issue={issue} canUpdate />);
        const button = screen.getByRole('button', { name });

        expect(button).toHaveAttribute('aria-disabled', 'true');
        expect(button).toHaveAccessibleDescription(message);
        press(key);
        fireEvent.click(button);

        expect(router.visit).not.toHaveBeenCalled();
        // One id, so a second press does not add a second toast.
        expect(vi.mocked(toast).mock.calls).toEqual([
            [message, { id: 'issue-step' }],
            [message, { id: 'issue-step' }],
        ]);
    });

    it.each(['the key', 'the button'])(
        'gives the focus back after the help that %s opened',
        async (way) => {
            render(
                <>
                    <a href="/">Before</a>
                    <IssueShortcuts issue={issue} canUpdate />
                </>,
            );
            const before =
                way === 'the key'
                    ? screen.getByRole('link', { name: 'Before' })
                    : screen.getByRole('button', {
                          name: 'Show the keyboard shortcuts',
                      });
            before.focus();

            if (way === 'the key') {
                fireEvent.keyDown(before, { key: '?' });
            } else {
                fireEvent.click(before);
            }

            fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
            await waitFor(() => expect(before).toHaveFocus());
        },
    );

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
