import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { RuleList, triggerText } from '@/components/alerts/RuleList';
import type { AlertChannel, AlertRule } from '@/types/alerts';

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
    { id: 1, name: 'On-call email', type: 'email', is_active: true },
    { id: 2, name: 'Incident bot', type: 'webhook', is_active: false },
];

function renderList(overrides: Partial<AlertRule> = {}, canManage = true) {
    const onDelete = vi.fn();
    render(
        <RuleList
            rules={[{ ...rule, ...overrides }]}
            channels={channels}
            canManage={canManage}
            onToggleActive={vi.fn()}
            onDelete={onDelete}
            toggling={() => false}
        />,
    );

    return { onDelete };
}

describe('triggerText', () => {
    it('names the numbers of a threshold rule', () => {
        expect(
            triggerText({
                ...rule,
                trigger: 'threshold',
                threshold_count: 500,
                threshold_window_minutes: 60,
            }),
        ).toBe('500 events in 60 minutes');
        expect(triggerText({ ...rule, trigger: 'regression' })).toBe(
            'A resolved issue comes back',
        );
    });
});

describe('RuleList', () => {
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

    it('gives the rule to onDelete', () => {
        const { onDelete } = renderList();

        fireEvent.click(
            screen.getByRole('button', { name: 'Delete the rule New issues' }),
        );

        expect(onDelete).toHaveBeenCalledWith(
            expect.objectContaining({ id: 7 }),
        );
    });

    it('shows no actions to a user who cannot manage the rules', () => {
        renderList({}, false);

        expect(screen.queryAllByRole('button')).toHaveLength(0);
    });
});
