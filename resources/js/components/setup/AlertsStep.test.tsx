import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { AlertsStep } from '@/components/setup/AlertsStep';
import {
    finishLastVisit,
    resetInertiaMock,
    setFlash,
    setFormState,
    setPageProps,
    submitted,
    visits,
} from '@/test/inertia-mock';
import type { ProjectAlerts, ProjectChannel } from '@/types/channels';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

const SLACK: ProjectChannel = {
    id: 9,
    name: 'Shop Slack',
    type: 'slack',
    target: 'https://hooks.slack.com/services/T/B/…',
    last_error: null,
};

const NOBODY: ProjectAlerts = {
    has_active_rule: true,
    channels: [],
    silent: {
        rules: ['New issues', 'Regressions'],
        every: true,
        has_channel: false,
    },
    choices: [],
};

function renderStep(alerts: ProjectAlerts = NOBODY, canManage = true): void {
    render(
        <AlertsStep
            project={{ id: 3, name: 'Shop' }}
            alerts={alerts}
            canManage={canManage}
        />,
    );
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
            screen.getByLabelText('Slack, Discord or other webhook URL'),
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
            channels: [{ ...SLACK, last_error: 'Slack returned HTTP 404.' }],
            silent: null,
            choices: [],
        });

        expect(screen.queryByRole('textbox')).toBeNull();
        expect(
            screen.getByText('The last send failed. Slack returned HTTP 404.'),
        ).toBeVisible();

        fireEvent.click(
            screen.getByRole('button', { name: 'Send a test to Shop Slack' }),
        );

        expect(visits.map(({ url, method }) => [method, url])).toEqual([
            ['post', '/projects/3/channels/9/test'],
        ]);
    });

    it('offers each channel of the organization with one action', () => {
        const pager = { ...SLACK, id: 4, name: 'Pager' };
        renderStep({
            ...NOBODY,
            channels: [pager],
            silent: { rules: ['New issues'], every: false, has_channel: true },
            choices: [pager, SLACK],
        });

        expect(screen.getByRole('status')).toHaveTextContent(
            'No one gets the alerts of the rule New issues in Shop.',
        );
        const choices = screen.getByRole('list', {
            name: 'The channels of the organization',
        });
        fireEvent.click(
            within(choices).getByRole('button', { name: 'Use Shop Slack' }),
        );

        expect(visits.map(({ url, method }) => [method, url])).toEqual([
            ['post', '/projects/3/channels/9'],
        ]);
        finishLastVisit();
        expect(
            screen.getByRole('list', { name: 'The channels of the alerts' }),
        ).toHaveFocus();
        // A new channel is possible too.
        expect(
            screen.getByLabelText(
                'Email address, or Slack, Discord or other webhook URL',
            ),
        ).toBeVisible();
    });

    it('sends a member to an admin', () => {
        renderStep({ ...NOBODY, choices: [SLACK] }, false);

        expect(screen.queryByRole('textbox')).toBeNull();
        expect(screen.queryByRole('button')).toBeNull();
        expect(screen.getByRole('status')).toHaveTextContent(
            'No one gets the alerts of Shop.Ask an admin to add a channel.',
        );
    });

    it('says when the project has no active rule', () => {
        renderStep({
            has_active_rule: false,
            channels: [],
            silent: null,
            choices: [],
        });

        expect(screen.queryByRole('textbox')).toBeNull();
        expect(
            screen.getByRole('link', { name: 'Open the alert rules' }),
        ).toHaveAttribute('href', '/projects/3/alerts');
    });
});
