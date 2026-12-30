import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import {
    ActivityFeed,
    describeActivity,
} from '@/components/issues/detail/ActivityFeed';
import type { ActivityItem } from '@/types/issues';

const form = {
    data: { body: '' },
    errors: {} as Record<string, string>,
    processing: false,
    setData: vi.fn(),
    submit: vi.fn(),
    reset: vi.fn(),
};

vi.mock('@inertiajs/react', async (importOriginal) => ({
    ...(await importOriginal<typeof import('@inertiajs/react')>()),
    useForm: () => form,
}));

const activity: ActivityItem[] = [
    {
        key: 'comment-2',
        type: 'comment',
        user: 'Ana',
        body: '<b>Look</b> at the import job.',
        data: null,
        created_at: '2026-12-13T10:01:00Z',
    },
    {
        key: 'activity-1',
        type: 'assigned',
        user: 'Ben',
        body: null,
        data: { assignee_id: 3, assignee_name: 'Ana' },
        created_at: '2026-12-13T10:00:00Z',
    },
];

describe('ActivityFeed', () => {
    beforeEach(() => {
        form.data = { body: '' };
        form.errors = {};
        form.processing = false;
        form.submit.mockClear();
    });

    it('lists the comments and the changes as text, newest first', () => {
        render(
            <ActivityFeed
                activity={activity}
                projectId={2}
                issueId={7}
                canComment
            />,
        );

        const items = within(screen.getByRole('list')).getAllByRole('listitem');
        expect(items[0]).toHaveTextContent('Ana commented');
        expect(items[0]).toHaveTextContent('<b>Look</b> at the import job.');
        expect(items[1]).toHaveTextContent('Ben assigned the issue to Ana');
    });

    it('has a labeled comment input that waits while it sends', () => {
        form.data = { body: 'A note' };
        form.processing = true;

        render(
            <ActivityFeed activity={[]} projectId={2} issueId={7} canComment />,
        );

        expect(screen.getByLabelText('Add a comment')).toBeInTheDocument();
        // A busy button keeps the focus and ignores clicks (B-039).
        expect(
            screen.getByRole('button', { name: 'Post the comment' }),
        ).toHaveAttribute('aria-busy', 'true');
        expect(screen.getByText('No activity yet.')).toBeInTheDocument();
    });

    it('sends the comment to the comments route', () => {
        form.data = { body: 'A note' };

        render(
            <ActivityFeed activity={[]} projectId={2} issueId={7} canComment />,
        );
        fireEvent.click(
            screen.getByRole('button', { name: 'Post the comment' }),
        );

        expect(form.submit).toHaveBeenCalledWith(
            expect.objectContaining({
                url: '/projects/2/issues/7/comments',
                method: 'post',
            }),
            expect.anything(),
        );
    });

    it('tells a reader why there is no comment input', () => {
        render(
            <ActivityFeed
                activity={[]}
                projectId={2}
                issueId={7}
                canComment={false}
            />,
        );

        expect(
            screen.queryByLabelText('Add a comment'),
        ).not.toBeInTheDocument();
        expect(screen.getByText(/You can read this issue/)).toBeInTheDocument();
    });

    it('describes a resolve in the next release after a release', () => {
        expect(
            describeActivity({
                ...activity[1],
                type: 'resolved_in_release',
                data: { release: 'cc-1.0.0', next_release: true },
            }),
        ).toBe('resolved the issue in the next release after cc-1.0.0');
        expect(
            describeActivity({
                ...activity[1],
                type: 'resolved_in_release',
                data: { release: 'cc-1.0.2' },
            }),
        ).toBe('resolved the issue in cc-1.0.2');
    });

    it('describes the ticket rows', () => {
        const data = {
            provider: 'github',
            external_key: 'acme/shop#57',
            url: 'https://github.com/acme/shop/issues/57',
        };

        expect(
            describeActivity({ ...activity[1], type: 'ticket_created', data }),
        ).toBe('created the GitHub issue acme/shop#57');
        expect(
            describeActivity({ ...activity[1], type: 'ticket_linked', data }),
        ).toBe('linked the ticket acme/shop#57');
        expect(
            describeActivity({ ...activity[1], type: 'ticket_unlinked', data }),
        ).toBe('unlinked the ticket acme/shop#57');
        expect(
            describeActivity({
                ...activity[1],
                type: 'ticket_created',
                data: { ...data, provider: 'linear', external_key: 'ENG-42' },
            }),
        ).toBe('created the Linear issue ENG-42');
    });

    it('describes the commit rows', () => {
        const data = {
            sha: '1111111111111111111111111111111111111111',
            short_sha: '1111111',
            repository: 'acme/shop',
            url: 'https://github.com/acme/shop/commit/1111111111111111111111111111111111111111',
            message: '<img src=x onerror=alert(1)>',
        };

        expect(
            describeActivity({
                ...activity[1],
                user: null,
                type: 'resolved_by_commit',
                data: { ...data, release: 'shop@1.1' },
            }),
        ).toBe(
            'resolved the issue in shop@1.1 with commit 1111111 in acme/shop',
        );
        expect(
            describeActivity({
                ...activity[1],
                type: 'resolved_by_commit',
                data: { ...data, release: null },
            }),
        ).toBe('resolved the issue with commit 1111111 in acme/shop');
        expect(
            describeActivity({
                ...activity[1],
                type: 'resolved_by_commit',
                data: { ...data, release: 'shop@1.0', next_release: true },
            }),
        ).toBe(
            'resolved the issue in the next release after shop@1.0 with commit 1111111 in acme/shop',
        );
        expect(
            describeActivity({
                ...activity[1],
                type: 'commit_referenced',
                data,
            }),
        ).toBe('referenced the issue in commit 1111111 in acme/shop');
    });

    it('describes a regression of the ingest', () => {
        expect(
            describeActivity({
                ...activity[1],
                type: 'regressed',
                data: { release: 'cc-1.0.2', event_id: 'abc' },
            }),
        ).toBe('reopened this issue: it came back in cc-1.0.2');
        expect(
            describeActivity({
                ...activity[1],
                type: 'regression',
                data: { release: null },
            }),
        ).toBe('reopened this issue: it came back');
    });

    it('links a rise of the level to its event', () => {
        const rise: ActivityItem = {
            key: 'activity-9',
            type: 'level_raised',
            user: null,
            body: null,
            data: { from: 'warning', to: 'fatal', event_id: 'abc' },
            created_at: '2026-12-13T10:02:00Z',
        };
        const feed = (item: ActivityItem) => (
            <ActivityFeed
                activity={[item]}
                projectId={2}
                issueId={7}
                canComment={false}
            />
        );
        const { rerender } = render(feed(rise));

        expect(screen.getByRole('listitem')).toHaveTextContent(
            'Mothtrap raised the level from warning to fatal',
        );
        expect(
            screen.getByRole('link', { name: 'View the event' }),
        ).toHaveAttribute('href', '/projects/2/issues/7?event=abc');

        // The retention deleted the event.
        rerender(feed({ ...rise, data: { ...rise.data, event_id: null } }));
        expect(screen.getByRole('listitem')).toHaveTextContent('to fatal');
        expect(screen.queryByRole('link')).not.toBeInTheDocument();
    });

    it('describes a mute with no end and an unknown type', () => {
        expect(
            describeActivity({ ...activity[1], type: 'muted', data: null }),
        ).toBe('muted the issue');
        expect(
            describeActivity({ ...activity[1], type: 'some_new_type' }),
        ).toBe('some new type');
    });
});

describe('describeActivity of a mute', () => {
    const row = (type: string, data: ActivityItem['data']): ActivityItem => ({
        key: 'activity-9',
        type,
        user: null,
        body: null,
        data,
        created_at: '2026-12-13T10:00:00Z',
    });

    it.each([
        [
            'muted',
            { condition: 'worse', count: 300 },
            'muted the issue until it gets worse',
        ],
        [
            'muted',
            { condition: 'events', count: 1000 },
            'muted the issue until 1,000 more events',
        ],
        [
            'muted',
            { condition: 'events', count: 1 },
            'muted the issue until 1 more event',
        ],
        ['muted', null, 'muted the issue'],
        ['unmuted', null, 'the mute ended'],
        [
            'unmuted',
            { condition: 'events', count: 100 },
            'opened the muted issue again. It came back after 100 more events.',
        ],
        [
            'unmuted',
            { condition: 'date', count: 37 },
            'opened the muted issue again. It came back because the time of the mute ended. It had 37 events while it was muted.',
        ],
        [
            'unmuted',
            { condition: 'date' },
            'opened the muted issue again. It came back because the time of the mute ended.',
        ],
    ])('%s with %o', (type, data, words) => {
        expect(describeActivity(row(type, data))).toBe(words);
    });
});
