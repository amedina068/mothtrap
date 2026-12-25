import { fireEvent, render, screen } from '@testing-library/react';
import type { ComponentProps, ReactNode } from 'react';
import { createRef } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { SdkSnippets } from '@/components/setup/SdkSnippetTabs';
import type { SdkSnippet } from '@/types/sdk-snippets';

vi.mock('@inertiajs/react', () => ({
    Link: ({
        href,
        children,
    }: {
        href: { url: string };
        children: ReactNode;
    }) => <a href={href.url}>{children}</a>,
}));

const KEY = 'mts_0123456789abcdef0123456789abcdef';

function snippet(id: string, label: string, code: string): SdkSnippet {
    return {
        id,
        label,
        package: id,
        steps: [
            { title: 'Install it.', language: 'bash', code, optional: false },
            {
                title: 'With Vite, add `release: import.meta.env.VITE_RELEASE` to it.',
                language: 'bash',
                code: 'npm run build',
                optional: true,
            },
        ],
    };
}

function renderSnippets(
    props: Partial<ComponentProps<typeof SdkSnippets>> = {},
) {
    const all = {
        projectId: 7,
        groups: [
            {
                id: 'mothtrap',
                label: 'Mothtrap SDKs',
                summary: '',
                snippets: [
                    snippet('laravel', 'Laravel', 'MOTHTRAP_KEY=mts_...'),
                    snippet('browser', 'Browser', "key: 'mtp_1'"),
                ],
                groups: [],
            },
        ],
        testEvent: {
            title: 'Send a test error with curl',
            description: 'It needs only curl.',
            language: 'bash',
            code: "curl -H 'Authorization: Bearer mts_...'",
        },
        connection: {
            mothtrap: { url: 'https://errors.example.com', browser_key: 'k' },
        },
        platform: 'laravel',
        serverKey: null,
        keyNote: createRef<HTMLParagraphElement>(),
        canManageKeys: true,
        makingKey: false,
        onMakeKey: vi.fn(),
        ...props,
    };

    return {
        ...render(<SdkSnippets {...all} />),
        onMakeKey: all.onMakeKey,
    };
}

const selected = () =>
    screen.queryByRole('tab', { selected: true })?.textContent;

/** Radix opens a tab on the mouse down. */
const open = (name: string) =>
    fireEvent.mouseDown(screen.getByRole('tab', { name }), { button: 0 });

describe('SdkSnippets', () => {
    it.each([
        ['laravel', 'Laravel'],
        ['javascript', 'Browser'],
        ['other', 'Other'],
        [null, undefined],
    ])('opens the steps of the platform %s', (platform, tab) => {
        renderSnippets({ platform });

        expect(
            screen.getByRole('tablist', { name: 'What is your app?' }),
        ).toBeInTheDocument();
        expect(selected()).toBe(tab);
    });

    it('puts the new server key into each step and the test command', () => {
        renderSnippets({ serverKey: KEY });

        expect(screen.getByText(`MOTHTRAP_KEY=${KEY}`)).toBeInTheDocument();
        expect(screen.queryByText(/mts_\.\.\./)).not.toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Make a new server key' }),
        ).not.toBeInTheDocument();

        open('Other');
        expect(
            screen.getByRole('group', { name: 'Test command' }),
        ).toHaveTextContent(`Bearer ${KEY}`);
    });

    it('offers a new key only where the steps need a server key', () => {
        const { onMakeKey } = renderSnippets();

        fireEvent.click(
            screen.getByRole('button', { name: 'Make a new server key' }),
        );
        expect(onMakeKey).toHaveBeenCalledOnce();

        open('Browser');
        expect(
            screen.queryByRole('button', { name: 'Make a new server key' }),
        ).not.toBeInTheDocument();
    });

    it('puts the optional steps below a title, and keeps the numbers', () => {
        renderSnippets();

        const title = screen.getByRole('heading', { name: 'Optional' });
        const [necessary, optional] = screen.getAllByRole('list');
        expect(necessary).toHaveTextContent('Install it.');
        expect(necessary).not.toHaveTextContent('With Vite');
        expect(
            title.compareDocumentPosition(necessary) &
                Node.DOCUMENT_POSITION_PRECEDING,
        ).toBeTruthy();
        expect(optional).toHaveAttribute('start', '2');
        expect(
            screen.getByRole('button', { name: 'Copy the code of step 2' }),
        ).toBeInTheDocument();
    });

    it('shows code in a step title, with line breaks between the words', () => {
        renderSnippets();

        const code = screen.getByText(
            (_, element) =>
                element?.tagName === 'CODE' &&
                element.textContent === 'release: import.meta.env.VITE_RELEASE',
        );
        expect(code.querySelectorAll('wbr')).toHaveLength(4);
        expect(screen.queryByText(/`/)).not.toBeInTheDocument();
    });

    it('sends a member to an admin for the server key', () => {
        renderSnippets({ canManageKeys: false });

        expect(
            screen.getByText(/Ask an owner or an admin for the server key/),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Make a new server key' }),
        ).not.toBeInTheDocument();
    });
});
