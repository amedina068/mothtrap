import { describe, expect, it } from 'vitest';

import type { IssueStateSnapshot } from '@/lib/issue-state';
import {
    cameBackText,
    issueStateRequest,
    undoErrorMessage,
    undoGroups,
} from '@/lib/issue-state';

const unresolved: IssueStateSnapshot = {
    id: 1,
    status: 'unresolved',
    resolved_in_release: null,
    muted_until: null,
    assignee: { id: 7 },
};

describe('undoGroups', () => {
    it('restores only the status when the action changed the status', () => {
        expect(undoGroups([unresolved], { status: 'resolved' })).toEqual([
            { ids: [1], change: { status: 'unresolved' } },
        ]);
    });

    it('restores only the assignee when the action changed the assignee', () => {
        expect(undoGroups([unresolved], { assignee_id: 9 })).toEqual([
            { ids: [1], change: { assignee_id: 7 } },
        ]);
        expect(
            undoGroups([{ ...unresolved, assignee: null }], { assignee_id: 9 }),
        ).toEqual([{ ids: [1], change: { assignee_id: null } }]);
    });

    it('restores the old release of a resolved issue', () => {
        const resolved = {
            ...unresolved,
            status: 'resolved' as const,
            resolved_in_release: '1.4.2',
        };

        expect(
            undoGroups([resolved], {
                status: 'resolved',
                in_next_release: true,
            }),
        ).toEqual([
            { ids: [1], change: { status: 'resolved', in_release: '1.4.2' } },
        ]);
    });

    it('restores a resolve in the next release as a resolve in the next release', () => {
        const resolved = {
            ...unresolved,
            status: 'resolved' as const,
            resolved_in_release: '1.4.2',
            resolved_in_next_release: true,
        };

        expect(undoGroups([resolved], { status: 'unresolved' })).toEqual([
            {
                ids: [1],
                change: { status: 'resolved', in_next_release: true },
            },
        ]);
    });

    it('sends unresolved to undo a resolve in the next release, which clears the release', () => {
        expect(
            undoGroups([unresolved], {
                status: 'resolved',
                in_next_release: true,
            }),
        ).toEqual([{ ids: [1], change: { status: 'unresolved' } }]);
    });

    it('restores the old end of a mute, also when it is in the past', () => {
        const muted = {
            ...unresolved,
            status: 'muted' as const,
            muted_until: '2026-01-01T00:00:00Z',
        };

        expect(undoGroups([muted], { status: 'resolved' })).toEqual([
            {
                ids: [1],
                change: {
                    status: 'muted',
                    muted_until: '2026-01-01T00:00:00Z',
                },
            },
        ]);
    });

    it('groups a bulk Undo by the previous state, one call for each group', () => {
        const groups = undoGroups(
            [
                { ...unresolved, id: 3 },
                { ...unresolved, id: 4, status: 'muted' },
                { ...unresolved, id: 5 },
            ],
            { status: 'resolved' },
        );

        expect(groups).toEqual([
            { ids: [3, 5], change: { status: 'unresolved' } },
            { ids: [4], change: { status: 'muted', muted_until: null } },
        ]);
    });

    it('uses the snapshot, not the state after a concurrent change', () => {
        // Another user or the ingest changed the issue after the snapshot.
        // Undo writes the snapshot values, so the last change wins.
        const snapshot = { ...unresolved };
        const groups = undoGroups([snapshot], { status: 'resolved' });
        snapshot.status = 'muted';

        expect(groups).toEqual([
            { ids: [1], change: { status: 'unresolved' } },
        ]);
    });

    it('gives no Undo when the snapshot does not have the old values', () => {
        const row = { id: 1, status: 'resolved' as const };

        expect(undoGroups([row], { status: 'muted' })).toBeNull();
        expect(undoGroups([row], { assignee_id: 2 })).toBeNull();
        expect(undoGroups([], { status: 'resolved' })).toBeNull();
        expect(undoGroups([unresolved], {})).toBeNull();
    });
});

describe('issueStateRequest', () => {
    it('sends one issue to its status or assignee endpoint', () => {
        expect(issueStateRequest(2, [1], { status: 'resolved' })).toEqual({
            route: { url: '/projects/2/issues/1/status', method: 'post' },
            data: { status: 'resolved' },
        });
        expect(issueStateRequest(2, [1], { assignee_id: null })).toEqual({
            route: { url: '/projects/2/issues/1/assignee', method: 'post' },
            data: { assignee_id: null },
        });
    });

    it('sends more issues to the bulk endpoint with their ids', () => {
        expect(issueStateRequest(2, [1, 3], { status: 'resolved' })).toEqual({
            route: { url: '/projects/2/issues/bulk', method: 'post' },
            data: { ids: [1, 3], status: 'resolved' },
        });
    });
});

describe('undoErrorMessage', () => {
    it.each([
        [
            { muted_until: 'The muted until field must be a date after now.' },
            'Could not undo. The old mute end time is in the past. Set a new mute.',
        ],
        [
            {
                assignee_id:
                    'The assignee must be a member of the organization of the project.',
            },
            'Could not undo. The old assignee is not a member now. Choose an assignee.',
        ],
        [
            { status: 'The selected status is invalid.' },
            'Could not undo. Reload the page, then try again.',
        ],
    ])('gives a plain message for %o', (errors, message) => {
        expect(undoErrorMessage(errors)).toBe(message);
    });
});

describe('undo of a mute with a condition', () => {
    it('mutes the issue again with the same condition', () => {
        const muted = {
            status: 'muted' as const,
            muted_until: null,
        };

        expect(
            undoGroups(
                [
                    {
                        ...muted,
                        id: 1,
                        mute_condition: 'worse',
                        mute_count: 60,
                    },
                    {
                        ...muted,
                        id: 2,
                        mute_condition: 'events',
                        mute_count: 5,
                    },
                    { ...muted, id: 3, mute_condition: null, mute_count: null },
                ],
                { status: 'resolved' },
            ),
        ).toEqual([
            { ids: [1], change: { status: 'muted', mute_condition: 'worse' } },
            {
                ids: [2],
                change: {
                    status: 'muted',
                    mute_condition: 'events',
                    mute_count: 5,
                },
            },
            { ids: [3], change: { status: 'muted', muted_until: null } },
        ]);
    });
});

describe('cameBackText', () => {
    it.each([
        [
            { condition: 'worse' as const, count: 52, usual: 0 },
            'It came back because it had 52 events in one hour.',
        ],
        [
            { condition: 'events' as const, count: 1 },
            'It came back after 1 more event.',
        ],
    ])('%o', (ended, words) => {
        expect(cameBackText(ended)).toBe(words);
    });
});
