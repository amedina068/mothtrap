import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { RuleList, triggerText } from '@/components/alerts/RuleList';
import { resetInertiaMock, setPageProps } from '@/test/inertia-mock';
import type { AlertChannel, AlertRule } from '@/types/alerts';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

beforeEach(resetInertiaMock);

const rule: AlertRule = {
    id: 7,
    name: 'New issues',
    trigger: 'new_issue',
    threshold_count: null,
    threshold_window_minutes: null,
    environment: null,
    min_level: null,
    cooldown_minutes: 60,
    is_active: true,
    last_fired_at: null,
    channel_ids: [],
};

const channels: AlertChannel[] = [
    {
        id: 1,
        name: 'On-call email',
        type: 'email',
        is_active: true,
        last_error: null,
        last_error_at: null,
    },
    {
        id: 2,
        name: 'Incident bot',
        type: 'webhook',
        is_active: false,
        last_error: 'The server returned HTTP 500.',
        last_error_at: '2026-12-28T10:00:00Z',
    },
    {
        id: 3,
        name: '#errors',
        type: 'slack',
        is_active: true,
        last_error: 'Slack returned HTTP 404.',
        last_error_at: '2026-12-28T10:00:00Z',
    },
];

function renderList(overrides: Partial<AlertRule> = {}, canManage = true) {
    const onDelete = vi.fn();
    const onToggleActive = vi.fn();
    const onEdit = vi.fn();
    render(
        <RuleList
            rules={[{ ...rule, ...overrides }]}
            channels={channels}
            canManage={canManage}
            onEdit={onEdit}
            onToggleActive={onToggleActive}
            onDelete={onDelete}
            toggling={() => false}
        />,
    );

    return { onDelete, onEdit, onToggleActive };
}

const threshold: Partial<AlertRule> = {
    trigger: 'threshold',
    threshold_count: 500,
    threshold_window_minutes: 60,
    cooldown_minutes: 120,
};

describe('triggerText', () => {
    it.each([
        [
            'a threshold rule names its numbers',
            threshold,
            '500 events in 60 minutes',
        ],
        [
            'a threshold of one is singular',
            {
                ...threshold,
                threshold_count: 1,
                threshold_window_minutes: 1,
            },
            '1 event in 1 minute',
        ],
        [
            'large numbers have separators',
            {
                ...threshold,
                threshold_count: 100000,
                threshold_window_minutes: 1440,
            },
            '100,000 events in 1,440 minutes',
        ],
        [
            'a regression rule names its trigger',
            { trigger: 'regression' } as Partial<AlertRule>,
            'A resolved issue comes back',
        ],
    ])('%s', (_case, overrides, text) => {
        expect(triggerText({ ...rule, ...overrides })).toBe(text);
    });
});

describe('RuleList', () => {
    it.each([
        [true, 'Pause'],
        [false, 'Resume'],
    ])(
        'with is_active %s, the button says %s and gives the rule to onToggleActive',
        (isActive, label) => {
            const { onToggleActive } = renderList({ is_active: isActive });

            const button = screen.getByRole('button', {
                name: `${label} the rule New issues`,
            });
            expect(button).toHaveTextContent(label);
            fireEvent.click(button);

            expect(onToggleActive).toHaveBeenCalledWith(
                expect.objectContaining({ id: 7, is_active: isActive }),
            );
        },
    );

    it('shows the cooldown of a threshold rule only', () => {
        renderList(threshold);
        expect(
            screen.getByText('(at most one for each issue in 120 minutes)', {
                exact: false,
            }),
        ).toBeInTheDocument();
    });

    it('shows a cooldown of one minute in the singular', () => {
        renderList({ ...threshold, cooldown_minutes: 1 });
        expect(
            screen.getByText('(at most one for each issue in 1 minute)', {
                exact: false,
            }),
        ).toBeInTheDocument();
    });

    it('shows no time for a cooldown of 0', () => {
        renderList({ ...threshold, cooldown_minutes: 0 });
        expect(
            screen.getByText('(no cooldown)', { exact: false }),
        ).toBeInTheDocument();
        expect(
            screen.queryByText('in 0 minutes', { exact: false }),
        ).not.toBeInTheDocument();
    });

    it('shows no cooldown for a new issue rule', () => {
        renderList();
        expect(
            screen.queryByText('at most one for each issue', { exact: false }),
        ).not.toBeInTheDocument();
    });

    it('warns when a rule has no channel', () => {
        renderList();

        expect(
            screen.getByRole('heading', { level: 2, name: 'New issues' }),
        ).toBeInTheDocument();
        expect(
            screen.getByText('No channel. This rule sends nothing.'),
        ).toBeInTheDocument();
        expect(screen.getByText('All environments')).toBeInTheDocument();
    });

    it('names the channels and marks a paused channel', () => {
        renderList({ channel_ids: [1, 2] });

        expect(screen.getByText('On-call email')).toBeInTheDocument();
        expect(screen.getByText('Incident bot')).toHaveTextContent(
            'Incident bot(paused)',
        );
        expect(
            screen.queryByText('No channel. This rule sends nothing.'),
        ).not.toBeInTheDocument();
    });

    it('marks only the channel whose last send failed', () => {
        renderList({ channel_ids: [1, 3] });

        expect(screen.getByText('#errors')).toHaveTextContent(
            '#errors(last send failed)',
        );
        expect(screen.getByText('On-call email')).toHaveTextContent(
            /^On-call email$/,
        );
    });

    it('marks an email channel when the server sends no email', () => {
        setPageProps({ mail_health: 'This server sends no email.' });
        renderList({ channel_ids: [1, 3] });

        expect(screen.getByText('On-call email')).toHaveTextContent(
            'On-call email(email is not set up)',
        );
    });

    it('calls the time of the rule a trigger, not a delivery', () => {
        renderList({
            channel_ids: [3],
            last_fired_at: '2026-12-28T10:00:00Z',
        });

        expect(screen.getByText('Last triggered')).toBeInTheDocument();
        expect(screen.queryByText('Last alert')).not.toBeInTheDocument();
    });

    it('gives the rule to onDelete', () => {
        const { onDelete } = renderList();

        fireEvent.click(
            screen.getByRole('button', { name: 'Delete the rule New issues' }),
        );

        expect(onDelete).toHaveBeenCalledWith(
            expect.objectContaining({ id: 7 }),
        );
    });

    it('gives the rule to onEdit', () => {
        const { onEdit } = renderList();

        fireEvent.click(
            screen.getByRole('button', { name: 'Edit the rule New issues' }),
        );

        expect(onEdit).toHaveBeenCalledWith(expect.objectContaining({ id: 7 }));
    });

    it('shows no actions to a user who cannot manage the rules', () => {
        renderList({}, false);

        expect(screen.queryAllByRole('button')).toHaveLength(0);
    });
});
