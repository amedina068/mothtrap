import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import Settings from '@/pages/projects/Settings';
import { resetInertiaMock, setFormState, submitted } from '@/test/inertia-mock';
import type { ProjectSettings } from '@/types/projects';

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
): void {
    render(
        <Settings
            project={{ ...project, ...changes }}
            default_rate_limit={defaultRateLimit}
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
