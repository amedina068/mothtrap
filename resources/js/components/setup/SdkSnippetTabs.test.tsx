import { fireEvent, render, screen, within } from '@testing-library/react';
import type { ComponentProps, ReactNode } from 'react';
import { createRef } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { SdkSnippets } from '@/components/setup/SdkSnippetTabs';
import type { ErrorState } from '@/components/setup/TestResult';
import type { SdkSnippet } from '@/types/sdk-snippets';

vi.mock('@inertiajs/react', () => ({
    Link: ({
        href,
        children,
    }: {
        href: string | { url: string };
        children: ReactNode;
    }) => <a href={typeof href === 'string' ? href : href.url}>{children}</a>,
}));

const WAITING: ErrorState = {
    status: 'waiting',
    issueUrl: null,
    late: false,
};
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
        firstError: WAITING,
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

    it('copies no code that has a placeholder in place of the key', () => {
        const { unmount } = renderSnippets();

        const block = screen.getByRole('group', {
            name: 'Code of step 1',
        }).parentElement!;
        expect(within(block).getAllByRole('button')).toEqual([
            within(block).getByRole('button', {
                name: 'Make a new server key',
            }),
        ]);

        open('Other');
        expect(
            screen.queryByRole('button', { name: 'Copy the test command' }),
        ).not.toBeInTheDocument();
        expect(
            screen.getAllByRole('button', { name: 'Make a new server key' }),
        ).toHaveLength(1);
        unmount();

        renderSnippets({ serverKey: KEY });
        expect(
            screen.getByRole('button', { name: 'Copy the code of step 1' }),
        ).toBeInTheDocument();

        open('Other');
        expect(
            screen.getByRole('button', { name: 'Copy the test command' }),
        ).toBeInTheDocument();
    });

    it('copies no code that has a placeholder in place of the browser key', () => {
        const vue = snippet('vue', 'Vue', "key: 'mtp_...'");
        vue.steps[0].other = { title: 'With Inertia:', code: "'mtp_...'" };
        const groups = [
            {
                id: 'mothtrap',
                label: '',
                summary: '',
                snippets: [vue],
                groups: [],
            },
        ];
        renderSnippets({
            platform: 'vue',
            groups,
            firstError: { ...WAITING, late: true },
        });

        for (const name of ['Code of step 1', 'Other code of step 1']) {
            const block = screen.getByRole('group', { name }).parentElement!;
            expect(within(block).queryByRole('button')).toBeNull();
        }
        // The other steps have no key.
        expect(
            screen.getByRole('button', { name: 'Copy the code of step 2' }),
        ).toBeInTheDocument();
        expect(screen.getByRole('link', { name: 'keys page' })).toHaveAttribute(
            'href',
            '/projects/7/keys',
        );
        expect(
            screen
                .getByText(/No error arrived yet/)
                .parentElement!.querySelector('li'),
        ).toHaveTextContent('The code has your key, not mtp_....');
    });

    it('has one primary button for a new key until an error arrives', () => {
        const button = () =>
            screen.getByRole('button', { name: 'Make a new server key' });
        const { unmount } = renderSnippets();
        expect(button()).toHaveAttribute('data-variant', 'default');
        unmount();

        renderSnippets({
            firstError: { ...WAITING, status: 'received', issueUrl: '/i/1' },
        });
        expect(button()).toHaveAttribute('data-variant', 'outline');
    });

    it('checks the key first when the page has no real key', () => {
        const firstError = { ...WAITING, late: true };
        const first = () => screen.getAllByRole('listitem', { hidden: false });
        const text = () => first().map((item) => item.textContent);
        const missing = 'MOTHTRAP_KEY has your key, not mts_....';

        const none = renderSnippets({ firstError });
        const checks = screen
            .getByText(/No error arrived yet/)
            .parentElement!.querySelectorAll('li');
        expect(checks[0]).toHaveTextContent(missing);

        open('Other');
        expect(text()[0]).toBe('The command has your key, not mts_....');

        open('Browser');
        expect(text()).not.toContain(missing);
        none.unmount();

        renderSnippets({ firstError, serverKey: KEY });
        expect(text()).not.toContain(missing);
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

    it('says that the new key is ready while no app is chosen', () => {
        renderSnippets({ platform: null, serverKey: KEY });

        const note = /Your new server key is ready\. Choose your app/;
        expect(screen.getByText(note)).toBeInTheDocument();

        open('Laravel');
        expect(screen.queryByText(note)).not.toBeInTheDocument();
        expect(screen.getByText(`MOTHTRAP_KEY=${KEY}`)).toBeInTheDocument();
    });

    it('shows the state of the error after the necessary steps', () => {
        const { unmount } = renderSnippets();
        const waiting = screen.getByText('Mothtrap waits for the error.');
        expect(
            waiting.compareDocumentPosition(
                screen.getByRole('heading', { name: 'Optional' }),
            ) & Node.DOCUMENT_POSITION_FOLLOWING,
        ).toBeTruthy();
        unmount();

        const late = renderSnippets({ firstError: { ...WAITING, late: true } });
        expect(screen.getByText('[mothtrap]')).toBeInTheDocument();
        expect(screen.getByText('.env')).toBeInTheDocument();
        late.unmount();

        renderSnippets({
            firstError: {
                status: 'received',
                issueUrl: '/projects/7/issues/1',
                late: true,
            },
        });
        expect(screen.getByRole('link', { name: 'Read it' })).toHaveAttribute(
            'href',
            '/projects/7/issues/1',
        );
        expect(screen.queryByText('[mothtrap]')).not.toBeInTheDocument();
    });

    it('names the step that starts the SDK when no error arrives', () => {
        const late = { ...WAITING, late: true };
        const python = snippet('python', 'Python', 'MOTHTRAP_KEY=mts_...');
        python.steps.splice(1, 0, {
            title: 'Start the SDK.',
            language: 'python',
            code: 'mothtrap.init()',
            optional: false,
            starts_sdk: true,
        });
        const groups = [
            {
                id: 'mothtrap',
                label: '',
                summary: '',
                snippets: [python],
                groups: [],
            },
        ];
        const check = /Your app has the code of step \d/;

        const { unmount } = renderSnippets({
            platform: 'python',
            groups,
            firstError: late,
        });
        expect(screen.getByText(check)).toHaveTextContent(
            'Your app has the code of step 2. This code starts the SDK.',
        );
        unmount();

        renderSnippets({ firstError: late });
        expect(screen.queryByText(check)).not.toBeInTheDocument();
    });

    it('does not choose an app with the focus of the keyboard', () => {
        renderSnippets({ platform: null });
        const laravel = screen.getByRole('tab', { name: 'Laravel' });

        fireEvent.focus(laravel);
        expect(selected()).toBeUndefined();

        fireEvent.keyDown(laravel, { key: 'Enter' });
        expect(selected()).toBe('Laravel');
    });

    it('shows the code for the other kind of file', () => {
        const node = snippet('node', 'Node.js', "require('sdk') // mts_...");
        node.steps[0].other = { title: 'With `import`:', code: 'import sdk' };
        renderSnippets({
            platform: 'node',
            groups: [
                {
                    id: 'mothtrap',
                    label: '',
                    summary: '',
                    snippets: [node],
                    groups: [],
                },
            ],
        });

        expect(
            screen.getByRole('group', { name: 'Other code of step 1' }),
        ).toHaveTextContent('import sdk');
    });

    it('sends a member to an admin for the server key', () => {
        renderSnippets({ canManageKeys: false });

        expect(
            screen.getByText(
                /Ask an owner or an admin to open this page and click/,
            ),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Make a new server key' }),
        ).not.toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Copy the code of step 1' }),
        ).not.toBeInTheDocument();
    });
});
