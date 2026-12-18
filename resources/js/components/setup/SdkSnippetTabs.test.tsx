import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { SdkSnippets } from '@/components/setup/SdkSnippetTabs';
import type { SdkGroup, SdkSnippet } from '@/types/sdk-snippets';

function snippet(id: string, label: string, code: string): SdkSnippet {
    return {
        id,
        label,
        package: id,
        steps: [{ title: 'Install the SDK.', language: 'bash', code }],
    };
}

const groups: SdkGroup[] = [
    {
        id: 'mothtrap',
        label: 'Mothtrap SDKs',
        summary: 'Use a Mothtrap SDK.',
        snippets: [
            snippet(
                'laravel',
                'Laravel',
                'composer require mothtrap/mothtrap-laravel',
            ),
        ],
        groups: [],
    },
    {
        id: 'legacy',
        label: 'Legacy SDKs',
        summary: 'The Sentry and Rollbar SDKs are deprecated.',
        snippets: [],
        groups: [
            {
                id: 'sentry',
                label: 'Sentry SDK',
                summary: 'Use the official Sentry SDK.',
                snippets: [
                    snippet('php', 'PHP', 'composer require sentry/sentry'),
                ],
                groups: [],
            },
        ],
    },
];

describe('SdkSnippets', () => {
    it('shows the Mothtrap snippets and keeps the legacy group closed', () => {
        render(<SdkSnippets groups={groups} />);

        expect(
            screen.getByRole('tablist', { name: 'Mothtrap SDKs platform' }),
        ).toBeInTheDocument();
        expect(
            screen.getByText('composer require mothtrap/mothtrap-laravel'),
        ).toBeInTheDocument();
        expect(
            screen.queryByText('composer require sentry/sentry'),
        ).not.toBeInTheDocument();

        const trigger = screen.getByRole('button', {
            name: 'Show the legacy SDKs',
        });
        expect(trigger).toHaveAttribute('aria-expanded', 'false');

        fireEvent.click(trigger);

        expect(
            screen.getByRole('button', { name: 'Hide the legacy SDKs' }),
        ).toHaveAttribute('aria-expanded', 'true');
        expect(
            screen.getByText('The Sentry and Rollbar SDKs are deprecated.'),
        ).toBeInTheDocument();
        expect(screen.getByRole('tab', { name: 'Sentry SDK' })).toHaveAttribute(
            'aria-selected',
            'true',
        );
        expect(
            screen.getByText('composer require sentry/sentry'),
        ).toBeInTheDocument();
    });
});
