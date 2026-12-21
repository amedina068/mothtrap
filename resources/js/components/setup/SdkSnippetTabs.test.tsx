import { render, screen } from '@testing-library/react';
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
];

describe('SdkSnippets', () => {
    it('shows the Mothtrap snippets with their platform tabs', () => {
        render(<SdkSnippets groups={groups} />);

        expect(
            screen.getByRole('tablist', { name: 'Mothtrap SDKs platform' }),
        ).toBeInTheDocument();
        expect(
            screen.getByText('composer require mothtrap/mothtrap-laravel'),
        ).toBeInTheDocument();
    });
});
