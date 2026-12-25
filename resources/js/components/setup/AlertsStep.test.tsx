import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { AlertsStep } from '@/components/setup/AlertsStep';
import {
    resetInertiaMock,
    setFlash,
    setFormState,
    setPageProps,
    submitted,
    visits,
} from '@/test/inertia-mock';
import type { ProjectAlerts } from '@/types/channels';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

const NOBODY: ProjectAlerts = { has_active_rule: true, channels: [] };

function renderStep(alerts: ProjectAlerts = NOBODY, canManage = true): void {
    render(<AlertsStep projectId={3} alerts={alerts} canManage={canManage} />);
}

function add(text: string): void {
    fireEvent.change(screen.getByRole('textbox'), { target: { value: text } });
    fireEvent.click(screen.getByRole('button', { name: 'Add the channel' }));
}

beforeEach(() => {
    resetInertiaMock();
});

describe('AlertsStep', () => {
    it.each([
        [
            ' ops@example.com ',
            {
                type: 'email',
                name: 'ops@example.com',
                address: 'ops@example.com',
            },
        ],
        [
            'https://hooks.slack.com/services/T/B/x',
            {
                type: 'slack',
                name: 'Slack',
                url: 'https://hooks.slack.com/services/T/B/x',
            },
        ],
        [
            'https://discord.com/api/webhooks/1/x',
            {
                type: 'discord',
                name: 'Discord',
                url: 'https://discord.com/api/webhooks/1/x',
            },
        ],
        [
            'https://user:pass@ops.example.com/hook?token=x',
            {
                type: 'webhook',
                name: 'ops.example.com',
                url: 'https://user:pass@ops.example.com/hook?token=x',
            },
        ],
    ])('finds the type of %s', (text, channel) => {
        renderStep();

        add(text);

        expect(submitted).toEqual([{ ...channel, project_id: 3 }]);
        expect(screen.getByRole('textbox')).toHaveValue('');
    });

    it('asks for a webhook and names the variables when the server sends no mail', () => {
        setPageProps({ mail_health: 'Mail is set to log.' });
        renderStep();

        expect(
            screen.getByLabelText('Slack or Discord webhook URL'),
        ).toBeVisible();
        expect(screen.getByText('MAIL_MAILER=smtp')).toBeVisible();

        add('ops@example.com');

        expect(submitted).toEqual([]);
        expect(screen.getByRole('textbox')).toBeInvalid();
        expect(screen.getByRole('textbox')).toHaveFocus();
        expect(
            screen.getByText(
                'This server does not send email. Enter a webhook URL.',
            ),
        ).toBeVisible();
    });

    it('explains a text that is not an address and not a URL', () => {
        renderStep();

        add('hooks.slack.com/services/T/B/x');

        expect(submitted).toEqual([]);
        expect(
            screen.getByText(
                'Enter an email address, or a webhook URL that starts with https://.',
            ),
        ).toBeVisible();
    });

    it('shows the error of the server', () => {
        setFormState({ errors: { url: 'The URL is not a public address.' } });
        renderStep();

        expect(
            screen.getByText('The URL is not a public address.'),
        ).toBeVisible();
    });

    it('shows the new signing secret one time', () => {
        setFlash({ channel_secret: 'whsec_example_value' });
        renderStep();

        add('https://ops.example.com/hook');

        expect(screen.getByText('whsec_example_value')).toBeVisible();
        fireEvent.click(screen.getByRole('button', { name: 'Done' }));
        expect(screen.queryByText('whsec_example_value')).toBeNull();
    });

    it('shows the channels with a test button and the last failure', () => {
        renderStep({
            has_active_rule: true,
            channels: [
                {
                    id: 9,
                    name: 'Slack',
                    type: 'slack',
                    target: 'https://hooks.slack.com/services/T/B/…',
                    is_active: true,
                    last_error: 'Slack returned HTTP 404.',
                },
            ],
        });

        expect(screen.queryByRole('textbox')).toBeNull();
        expect(
            screen.getByText('The last send failed. Slack returned HTTP 404.'),
        ).toBeVisible();

        fireEvent.click(
            screen.getByRole('button', { name: 'Send a test to Slack' }),
        );

        expect(visits.map(({ url, method }) => [method, url])).toEqual([
            ['post', '/channels/9/test'],
        ]);
    });

    it('sends a member to an admin', () => {
        renderStep(NOBODY, false);

        expect(screen.queryByRole('textbox')).toBeNull();
        expect(
            screen.getByText(
                'No one gets the alerts of this project. Ask an admin to add a channel.',
            ),
        ).toBeVisible();
    });

    it('says when the project has no active rule', () => {
        renderStep({ has_active_rule: false, channels: [] });

        expect(screen.queryByRole('textbox')).toBeNull();
        expect(
            screen.getByRole('link', { name: 'Open the alert rules' }),
        ).toHaveAttribute('href', '/projects/3/alerts');
    });
});
