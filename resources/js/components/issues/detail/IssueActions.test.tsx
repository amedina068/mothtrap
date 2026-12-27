import {
    cleanup,
    fireEvent,
    render,
    screen,
    waitFor,
} from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { IssueActions } from '@/components/issues/detail/IssueActions';
import { rememberIssueList } from '@/lib/issue-history';
import type { IssueSummary } from '@/types/issues';

const mutation = vi.hoisted(() => ({
    running: null as string | null,
    changeIssueState: vi.fn(),
    run: vi.fn(),
}));

// `processing()` with no key is true while any request runs.
vi.mock('@/hooks/use-mutation', () => ({
    useMutation: () => ({
        processing: (key?: string) =>
            mutation.running !== null &&
            (key === undefined || key === mutation.running),
        changeIssueState: mutation.changeIssueState,
        run: mutation.run,
    }),
}));

const issue = {
    id: 7,
    short_id: 'MOTH-7',
    project_id: 2,
    status: 'unresolved',
    last_release: null,
    assignee: null,
    times_seen: 1240,
} as unknown as IssueSummary;

function show(
    canDelete = false,
    status: IssueSummary['status'] = 'unresolved',
): void {
    render(
        <IssueActions
            issue={{ ...issue, status }}
            members={[]}
            canUpdate
            canDelete={canDelete}
        />,
    );
}

/** Opens a menu with the keyboard: jsdom has no pointer events. */
function openMenu(name: string): void {
    fireEvent.keyDown(screen.getByRole('button', { name }), { key: 'Enter' });
}

describe('IssueActions', () => {
    beforeEach(() => {
        mutation.running = null;
        mutation.changeIssueState.mockClear();
        mutation.run.mockClear();
    });

    it('resolves, mutes and assigns with the keyboard', () => {
        show();
        const press = (key: string) =>
            fireEvent.keyDown(document.body, { key });

        press('e');
        expect(mutation.changeIssueState).toHaveBeenLastCalledWith(
            'status',
            2,
            [expect.objectContaining({ id: 7 })],
            { status: 'resolved' },
            expect.anything(),
        );
        press('m');
        expect(mutation.changeIssueState).toHaveBeenLastCalledWith(
            'mute',
            2,
            [expect.objectContaining({ id: 7 })],
            expect.objectContaining({ status: 'muted' }),
            expect.anything(),
        );
        press('a');
        expect(screen.getByRole('menu')).toBeVisible();
    });

    it('ignores the keys when they have no button', () => {
        show(false, 'resolved');
        fireEvent.keyDown(document.body, { key: 'e' });
        fireEvent.keyDown(document.body, { key: 'm' });
        cleanup();
        mutation.running = 'assign';
        show();
        fireEvent.keyDown(document.body, { key: 'e' });

        expect(mutation.changeIssueState).not.toHaveBeenCalled();
    });

    it('disables the status controls while an assign request runs', () => {
        mutation.running = 'assign';
        show(true);

        for (const name of [
            'Resolve',
            'More resolve options',
            'Mute',
            'More mute options',
            'Delete',
        ]) {
            expect(screen.getByRole('button', { name })).toBeDisabled();
        }
        expect(screen.getByRole('button', { name: 'Assign' })).toHaveAttribute(
            'aria-busy',
            'true',
        );
    });

    it('mutes until it gets worse with one click', () => {
        show();
        fireEvent.click(screen.getByRole('button', { name: 'Mute' }));

        expect(mutation.changeIssueState.mock.calls[0][3]).toEqual({
            status: 'muted',
            mute_condition: 'worse',
        });
    });

    it('shows the spinner of a mute on the Mute button only', () => {
        mutation.running = 'mute';
        show();

        expect(screen.getByRole('button', { name: 'Mute' })).toHaveAttribute(
            'aria-busy',
            'true',
        );
        expect(
            screen.getByRole('button', { name: 'Resolve' }),
        ).not.toHaveAttribute('aria-busy', 'true');
    });

    it('uses the key of the mute for a mute, an unmute and their undo', () => {
        show();
        fireEvent.click(screen.getByRole('button', { name: 'Mute' }));
        cleanup();
        show(false, 'muted');
        fireEvent.click(screen.getByRole('button', { name: 'Unmute' }));
        cleanup();
        show(false, 'resolved');
        fireEvent.click(screen.getByRole('button', { name: 'Unresolve' }));

        const calls = mutation.changeIssueState.mock.calls;
        expect(calls.map(([key]) => key)).toEqual(['mute', 'mute', 'status']);
        // An Undo of each one moves the focus to the button of the new state.
        expect(calls.every((call) => call[4].onUndo !== undefined)).toBe(true);
    });

    it('shows the spinner of the undo of a mute on Unmute', () => {
        mutation.running = 'mute';
        show(false, 'muted');

        expect(screen.getByRole('button', { name: 'Unmute' })).toHaveAttribute(
            'aria-busy',
            'true',
        );
    });

    it('moves the focus to Resolve when the request of an unmute ends', () => {
        const actions = (status: IssueSummary['status']) => (
            <IssueActions
                issue={{ ...issue, status }}
                members={[]}
                canUpdate
                canDelete={false}
            />
        );
        const { rerender } = render(actions('muted'));
        screen.getByRole('button', { name: 'Unmute' }).focus();

        // The new status comes before the end of the request.
        mutation.running = 'mute';
        rerender(actions('unresolved'));
        expect(screen.getByRole('button', { name: 'Resolve' })).toBeDisabled();

        mutation.running = null;
        rerender(actions('unresolved'));
        expect(screen.getByRole('button', { name: 'Resolve' })).toHaveFocus();
    });

    it('mutes with no end from the menu', async () => {
        show();
        openMenu('More mute options');
        fireEvent.click(
            await screen.findByRole('menuitem', { name: 'Until I unmute it' }),
        );
        expect(mutation.changeIssueState.mock.calls[0][3]).toEqual({
            status: 'muted',
            muted_until: null,
        });
    });

    it('asks for the number of events of a mute', async () => {
        show();
        openMenu('More mute options');
        fireEvent.click(
            await screen.findByRole('menuitem', { name: 'Until more events…' }),
        );
        fireEvent.change(await screen.findByLabelText('Number of events'), {
            target: { value: '250' },
        });
        fireEvent.submit(screen.getByLabelText('Number of events'));
        expect(mutation.changeIssueState.mock.calls[0][3]).toEqual({
            status: 'muted',
            mute_condition: 'events',
            mute_count: 250,
        });
    });

    it('asks before a delete and says what goes away', async () => {
        rememberIssueList(2, 'status=all&page=2');
        show(true);
        openMenu('Delete');
        fireEvent.click(
            await screen.findByRole('menuitem', {
                name: /^Delete and discard…/,
            }),
        );

        const dialog = await screen.findByRole('alertdialog', {
            name: 'Delete the issue MOTH-7 and discard?',
        });
        expect(dialog).toHaveTextContent('1,240 events go away');
        expect(dialog).toHaveTextContent('You cannot undo this.');
        expect(dialog).toHaveTextContent(
            'The title and the culprit stay on the page of the discarded errors',
        );
        expect(dialog).toHaveTextContent(
            'A delete with no discard removes them too.',
        );
        expect(mutation.run).not.toHaveBeenCalled();

        fireEvent.click(
            screen.getByRole('button', { name: 'Delete and discard' }),
        );
        const [, route, options] = mutation.run.mock.calls[0];
        expect(route).toMatchObject({
            url: '/projects/2/issues/7',
            method: 'delete',
        });
        expect(options.data).toEqual({
            discard: true,
            list: 'status=all&page=2',
        });
        expect(options.replace).toBe(true);
    });

    it('says nothing of a discard in the dialog of a plain delete', async () => {
        show(true);
        openMenu('Delete');
        fireEvent.click(
            await screen.findByRole('menuitem', { name: /^Delete…/ }),
        );

        expect(await screen.findByRole('alertdialog')).not.toHaveTextContent(
            'discard',
        );
    });

    it('gives the focus back to the menu button after a cancel', async () => {
        show(true);
        openMenu('Delete');
        fireEvent.click(
            await screen.findByRole('menuitem', { name: /^Delete…/ }),
        );
        fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }));

        await waitFor(() =>
            expect(
                screen.getByRole('button', { name: 'Delete' }),
            ).toHaveFocus(),
        );
        expect(mutation.run).not.toHaveBeenCalled();
    });

    it('has no delete for a member who cannot delete', () => {
        show();

        expect(
            screen.queryByRole('button', { name: 'Delete' }),
        ).not.toBeInTheDocument();
    });
});
