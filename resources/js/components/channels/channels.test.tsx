import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { ChannelForm } from '@/components/channels/ChannelForm';
import { DeleteChannelDialog } from '@/components/channels/DeleteChannelDialog';
import { TestChannelButton } from '@/components/channels/TestChannelButton';
import { resetInertiaMock, submitted, visits } from '@/test/inertia-mock';
import type { Channel, ChannelField } from '@/types/channels';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

const KEY = 'e93facc04764012d7bfb002500d5d1a6';

const FIELDS: Record<string, ChannelField[]> = {
    pagerduty: [
        {
            name: 'routing_key',
            label: 'Integration key',
            input: 'text',
            secret: true,
            placeholder: null,
        },
        {
            name: 'region',
            label: 'Service region',
            input: 'select',
            secret: false,
            placeholder: null,
            options: [
                { value: 'us', label: 'US' },
                { value: 'eu', label: 'EU' },
            ],
        },
    ],
};

const PAGERDUTY: Channel = {
    id: 9,
    type: 'pagerduty',
    name: 'On call',
    is_active: true,
    target: 'events.eu.pagerduty.com',
    editable: {
        routing_key: { value: null, set: true },
        region: { value: 'eu', set: true },
    },
    last_error: null,
    last_error_at: null,
    rules_count: 0,
    other_rules_count: 0,
};

function renderForm(channel: Channel | null): void {
    render(
        <ChannelForm
            open
            onOpenChange={() => {}}
            channel={channel}
            types={['pagerduty']}
            fields={FIELDS}
            onNewSecret={() => {}}
            onCreated={() => {}}
        />,
    );
}

beforeEach(() => {
    resetInertiaMock();
});

describe('the form of a PagerDuty channel', () => {
    it('sends the US region when a person pastes only the key', () => {
        renderForm(null);

        fireEvent.change(screen.getByLabelText('Name'), {
            target: { value: 'On call' },
        });
        fireEvent.change(screen.getByLabelText('Integration key'), {
            target: { value: KEY },
        });
        expect(screen.getByLabelText('Service region')).toHaveValue('us');
        fireEvent.click(
            screen.getByRole('button', { name: 'Add the channel' }),
        );

        expect(submitted).toEqual([
            expect.objectContaining({
                type: 'pagerduty',
                routing_key: KEY,
                region: 'us',
            }),
        ]);
    });

    it('keeps the stored region and shows no stored key', () => {
        renderForm(PAGERDUTY);

        expect(screen.getByLabelText(/^Integration key/)).toHaveValue('');
        expect(screen.getByLabelText('Service region')).toHaveValue('eu');
    });
});

describe('the test of a PagerDuty channel', () => {
    it('asks first, because it can notify the person on call', () => {
        render(<TestChannelButton channel={PAGERDUTY} />);

        fireEvent.click(
            screen.getByRole('button', { name: 'Send a test to On call' }),
        );
        expect(visits).toEqual([]);
        expect(screen.getByRole('alertdialog')).toHaveTextContent(
            'PagerDuty can notify the person on call.',
        );

        fireEvent.click(screen.getByRole('button', { name: 'Send the test' }));
        expect(visits.map(({ url, method }) => [method, url])).toEqual([
            ['post', '/channels/9/test'],
        ]);
    });
});

describe('the delete of a channel', () => {
    it.each([
        ['pagerduty', true],
        ['slack', false],
    ])('of the type %s names the open incidents: %s', (type, named) => {
        render(
            <DeleteChannelDialog
                open
                onOpenChange={() => {}}
                onConfirm={() => {}}
                processing={false}
                fallbackFocus={{ current: null }}
                channel={{ ...PAGERDUTY, type }}
            />,
        );

        const text = screen.getByRole('alertdialog').textContent ?? '';
        expect(text.includes('Its open incidents stay open')).toBe(named);
    });
});
