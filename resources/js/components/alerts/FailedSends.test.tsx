import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { FailedSends } from '@/components/alerts/FailedSends';
import { resetInertiaMock, setPageProps } from '@/test/inertia-mock';
import type { AlertChannel, AlertRule } from '@/types/alerts';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

const slack: AlertChannel = {
    id: 1,
    name: '#errors',
    type: 'slack',
    is_active: true,
    last_error: 'Slack returned HTTP 404.',
    last_error_at: '2026-12-28T10:00:00Z',
};

const rule = {
    id: 7,
    name: 'New issues',
    is_active: true,
    channel_ids: [1, 2],
} as AlertRule;

function renderBanner(
    channels: AlertChannel[],
    changes: Partial<AlertRule> = {},
): void {
    render(
        <FailedSends
            projectId={3}
            rules={[{ ...rule, ...changes }]}
            channels={channels}
        />,
    );
}

beforeEach(() => {
    resetInertiaMock();
    setPageProps({ workspace: { projects: [{ id: 3 }] } });
});

describe('FailedSends', () => {
    it('names the channel, the cause and the page that corrects it', () => {
        renderBanner([slack]);

        expect(screen.getByRole('status')).toHaveTextContent(
            'The last send to #errors failed.',
        );
        expect(screen.getByText('Slack returned HTTP 404.')).toBeVisible();
        expect(
            screen.getByRole('link', { name: 'Open the channels' }),
        ).toHaveAttribute('href', '/channels');
    });

    it('lists each channel when more than one failed', () => {
        renderBanner([
            slack,
            {
                ...slack,
                id: 2,
                name: 'Incident bot',
                type: 'webhook',
                last_error: 'The request timed out.',
            },
        ]);

        expect(screen.getByRole('status')).toHaveTextContent(
            'The last send to 2 channels failed.',
        );
        expect(screen.getAllByRole('listitem')).toHaveLength(2);
        expect(screen.getAllByRole('listitem')[1]).toHaveTextContent(
            'Incident bot: The request timed out.',
        );
    });

    it('has no link when the channels page shows another organization', () => {
        setPageProps({ workspace: { projects: [{ id: 99 }] } });
        renderBanner([slack]);

        expect(screen.queryByRole('link')).not.toBeInTheDocument();
    });

    it.each([
        ['the channel works again', { last_error: null }, {}],
        ['the channel is paused', { is_active: false }, {}],
        ['the rule is paused', {}, { is_active: false }],
        ['no rule uses the channel', {}, { channel_ids: [2] }],
    ])('shows nothing when %s', (_case, channel, changes) => {
        renderBanner([{ ...slack, ...channel }], changes);

        expect(screen.queryByRole('status')).not.toBeInTheDocument();
    });

    it('leaves an email channel to the email banner', () => {
        setPageProps({ mail_health: 'This server sends no email.' });
        renderBanner([{ ...slack, type: 'email' }]);

        expect(screen.queryByRole('status')).not.toBeInTheDocument();
    });
});
