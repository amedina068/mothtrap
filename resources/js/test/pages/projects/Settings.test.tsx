import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import Settings from '@/pages/projects/Settings';
import { resetInertiaMock, setFormState, submitted } from '@/test/inertia-mock';
import type { ProjectSettings } from '@/types/projects';
import type { ProjectAccess } from '@/types/teams';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));
vi.mock('@/layouts/AppLayout', () => ({
    default: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

const project: ProjectSettings = {
    id: 4,
    name: 'Example Shop',
    slug: 'example-shop',
    platform: 'laravel',
    event_retention_days: 90,
    rate_limit_per_minute: 600,
    issue_limit_per_minute: null,
    scrub_defaults: true,
    scrub_rules: ['iban'],
    scrub_allow: [],
    hide_emails: false,
};

function renderPage(
    update = true,
    changes: Partial<ProjectSettings> = {},
    defaultRateLimit: number | null = 1000,
    access: ProjectAccess = { is_restricted: false, teams: [] },
): void {
    render(
        <Settings
            project={{ ...project, ...changes }}
            default_rate_limit={defaultRateLimit}
            access={access}
            platforms={[{ value: 'laravel', label: 'Laravel' }]}
            environments={[]}
            omitted_environments={0}
            repository={{ link: null } as never}
            github={null}
            can={{ update, delete: update }}
        />,
    );
}

/** The closed part of the project, not the one of the repository. */
function advanced(): HTMLDetailsElement {
    return screen
        .getByRole('heading', { level: 2, name: 'Advanced' })
        .closest('details')!;
}

describe('project settings page', () => {
    beforeEach(resetInertiaMock);

    it('keeps the settings that most teams never change in a closed part', () => {
        renderPage();

        expect(advanced().open).toBe(false);

        for (const label of [
            'Event retention (days)',
            'Rate limit (events each minute)',
            'Limit for each issue (events each minute)',
            'Use the default rules',
            'Laravel',
        ]) {
            expect(advanced()).toContainElement(screen.getByLabelText(label));
        }

        expect(advanced()).not.toContainElement(screen.getByLabelText('Name'));
    });

    it('shows the present values while the part is closed', () => {
        renderPage();

        expect(advanced().querySelector('summary')).toHaveTextContent(
            'Events stay 90 days. At most 600 events each minute. No limit for each issue. Passwords and tokens are hidden. 1 own filter rule.',
        );
    });

    it.each<[string, Partial<ProjectSettings>, string]>([
        [
            'names the allowed keys, and does not say that passwords are hidden',
            { scrub_rules: [], scrub_allow: ['password', 'token'] },
            'The default filter rules are on. Not hidden: password, token.',
        ],
        [
            'counts the own rules apart from the allowed keys',
            { scrub_rules: ['iban', 'phone'], scrub_allow: ['session_kind'] },
            'The default filter rules are on. Not hidden: session_kind. 2 own filter rules.',
        ],
        [
            'shortens a long list of allowed keys',
            { scrub_rules: [], scrub_allow: ['a', 'b', 'c', 'd', 'e'] },
            'The default filter rules are on. Not hidden: a, b, c and 2 more.',
        ],
        [
            // An own rule wins over an allowed key.
            'does not name an allowed key that an own rule hides',
            { scrub_rules: ['Token'], scrub_allow: ['user_token'] },
            'Passwords and tokens are hidden. 1 own filter rule.',
        ],
        [
            // The rule does not hide the key `userToken`.
            'names an allowed key that an own rule hides only in one spelling',
            { scrub_rules: ['user_token'], scrub_allow: ['user_token'] },
            'The default filter rules are on. Not hidden: user_token. 1 own filter rule.',
        ],
        [
            'says that nothing is hidden when the default rules are off',
            {
                scrub_defaults: false,
                hide_emails: true,
                scrub_rules: [],
                scrub_allow: ['password'],
            },
            'Passwords and tokens are not hidden.',
        ],
        [
            'names the own rules when the default rules are off',
            { scrub_defaults: false, scrub_rules: ['password', 'iban'] },
            'The default filter rules are off. Hidden: only keys with password, iban.',
        ],
    ])('%s', (_name, changes, expected) => {
        renderPage(true, changes);

        const text = advanced().querySelector('summary')!.textContent!;
        expect(text.slice(text.indexOf('each issue. ') + 12)).toBe(expected);
    });

    it.each([
        [1000, 'At most 1,000 events each minute.', '1,000 (default)'],
        [250, 'At most 250 events each minute.', '250 (default)'],
        [null, 'No rate limit.', 'No limit'],
    ])(
        'shows the limit that applies when the field is empty and the default is %s',
        (defaultRateLimit, sentence, placeholder) => {
            renderPage(true, { rate_limit_per_minute: null }, defaultRateLimit);

            expect(advanced().querySelector('summary')).toHaveTextContent(
                sentence,
            );
            const field = screen.getByLabelText(
                'Rate limit (events each minute)',
            );
            expect(field).toHaveValue(null);
            expect(field).toHaveAttribute('placeholder', placeholder);
            expect(field).toHaveAccessibleDescription(
                defaultRateLimit === null
                    ? 'Over the limit, the SDK gets 429 with Retry-After.'
                    : 'To accept more events, type a higher number. Over the limit, the SDK gets 429 with Retry-After.',
            );
        },
    );

    it('saves the name and keeps the saved advanced settings', () => {
        renderPage();
        fireEvent.change(screen.getByLabelText('Name'), {
            target: { value: 'New name' },
        });
        fireEvent.click(screen.getByRole('button', { name: 'Save the name' }));

        expect(submitted).toEqual([
            {
                name: 'New name',
                platform: 'laravel',
                event_retention_days: '90',
                rate_limit_per_minute: '600',
                issue_limit_per_minute: '',
                scrub_defaults: true,
                scrub_rules: ['iban'],
                scrub_allow: [],
                hide_emails: false,
            },
        ]);
    });

    it('saves the advanced settings with the saved name', () => {
        renderPage();
        fireEvent.change(screen.getByLabelText('Event retention (days)'), {
            target: { value: '30' },
        });
        fireEvent.click(
            screen.getByRole('button', { name: 'Save the advanced settings' }),
        );

        expect(submitted).toEqual([
            expect.objectContaining({
                name: 'Example Shop',
                event_retention_days: '30',
            }),
        ]);
    });

    it('opens the part when a field in it has an error', () => {
        setFormState({ errors: { event_retention_days: 'Too many days.' } });
        renderPage();

        expect(advanced().open).toBe(true);
        expect(within(advanced()).getByText('Too many days.')).toBeVisible();
    });

    it('has no save button for a member', () => {
        renderPage(false);

        expect(screen.queryByRole('button', { name: /^Save/ })).toBeNull();
        expect(screen.getByLabelText('Name')).toBeDisabled();
        expect(screen.getByLabelText('Event retention (days)')).toBeDisabled();
    });
});

describe('who can see the project', () => {
    beforeEach(resetInertiaMock);

    const teams = [
        { id: 5, name: 'Payments', members: 1, selected: true },
        { id: 6, name: 'Mobile', members: 3, selected: false },
    ];

    function section(): HTMLElement {
        return screen.getByRole('region', { name: 'Who can see this project' });
    }

    it('shows no team until the user restricts the project', () => {
        renderPage(true, {}, 1000, { is_restricted: false, teams });
        const restricted = within(section()).getByLabelText(
            'Only some teams can see this project',
        );

        expect(restricted).not.toBeChecked();
        expect(within(section()).queryByText('Teams')).not.toBeInTheDocument();

        fireEvent.click(restricted);
        expect(
            within(section()).getByRole('checkbox', {
                name: 'Mobile 3 people',
            }),
        ).not.toBeChecked();
    });

    it('saves the teams that the user selects', () => {
        renderPage(true, {}, 1000, { is_restricted: true, teams });

        fireEvent.click(
            within(section()).getByRole('checkbox', {
                name: 'Mobile 3 people',
            }),
        );
        fireEvent.click(
            within(section()).getByRole('button', { name: 'Save the access' }),
        );

        expect(submitted.at(-1)).toEqual({
            is_restricted: true,
            team_ids: [5, 6],
        });
    });

    it('says that a project with no team is for the owners and the admins', () => {
        renderPage(true, {}, 1000, { is_restricted: true, teams });

        fireEvent.click(
            within(section()).getByRole('checkbox', {
                name: 'Payments 1 person',
            }),
        );

        expect(section()).toHaveTextContent(
            'Only the owners and the admins can see this project.',
        );
    });

    it('links to the members page when the organization has no team', () => {
        renderPage(true, {}, 1000, { is_restricted: true, teams: [] });

        expect(
            within(section()).getByRole('link', { name: 'Make a team' }),
        ).toHaveAttribute('href', '/members');
    });

    it.each<[string, ProjectAccess]>([
        [
            'Each member of the organization can see this project.',
            { is_restricted: false, teams: [] },
        ],
        [
            'Only these teams, the owners and the admins can see this project: Payments.',
            { is_restricted: true, teams: [teams[0]!] },
        ],
    ])('tells a member: %s', (sentence, access) => {
        renderPage(false, {}, 1000, access);

        expect(section()).toHaveTextContent(sentence);
        expect(within(section()).queryByRole('checkbox')).toBeNull();
    });
});
