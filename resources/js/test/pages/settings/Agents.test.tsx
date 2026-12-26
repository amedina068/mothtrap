import { act, fireEvent, render, screen, within } from '@testing-library/react';
import type { ComponentProps, ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import Agents from '@/pages/settings/Agents';
import { resetInertiaMock, router, visits } from '@/test/inertia-mock';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

vi.mock('@/layouts/SettingsLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <>{children}</>,
}));

const VALUE = '7|abcdef';
const variable = {
    title: 'Set the token.',
    language: 'bash',
    code: "export MOTHTRAP_TOKEN='<token>'",
    note: null,
};
const props: ComponentProps<typeof Agents> = {
    clients: [
        {
            id: 'claude',
            name: 'Claude Code',
            steps: [
                variable,
                {
                    title: 'Add it.',
                    language: 'bash',
                    code: 'claude mcp add',
                    note: 'It is in `~/.claude.json`.',
                },
            ],
            help: 'Run `claude mcp list`.',
        },
        {
            id: 'codex',
            name: 'Codex',
            steps: [
                variable,
                {
                    title: 'Add it.',
                    language: 'bash',
                    code: 'codex mcp add',
                    note: null,
                },
            ],
            help: 'Run `codex mcp list`.',
        },
    ],
    firstPrompt: 'List my Mothtrap projects.',
    tokenPlace: '<token>',
    expiry: '90d',
    agents: [],
};

/** Clicks the button and gives the new token of the server. */
function makeToken(name: string, id = 7, value = VALUE): void {
    fireEvent.click(
        screen.getByRole('button', { name: `Make a token for ${name}` }),
    );
    const { onFlash, onFinish } = visits.at(-1)?.options as {
        onFlash: (flash: object) => void;
        onFinish: () => void;
    };
    act(() => {
        onFlash({ api_token: { id, name, value } });
        onFinish();
    });
}

function used(id: number, name: string) {
    return { id, name, last_used_at: '2026-12-26T10:00:00Z' };
}

function openTab(name: string): void {
    fireEvent.mouseDown(screen.getByRole('tab', { name }));
}

describe('Agents', () => {
    beforeEach(resetInertiaMock);
    afterEach(() => {
        vi.useRealTimers();
    });

    it('shows the steps of the chosen agent, with no token', () => {
        render(<Agents {...props} />);

        expect(screen.getByText('claude mcp add')).toBeInTheDocument();
        expect(screen.getByText(variable.code)).toBeInTheDocument();
        expect(screen.getByText(/It works for 90 days/)).toBeInTheDocument();
        expect(screen.getByText('No agent has a token.')).toBeInTheDocument();

        fireEvent.mouseDown(screen.getByRole('tab', { name: 'Codex' }));
        expect(screen.getByText('codex mcp add')).toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Make a token for Codex' }),
        ).toBeInTheDocument();
    });

    it('puts the new token in step 2 only, and moves the focus', () => {
        render(<Agents {...props} />);
        makeToken('Claude Code');

        expect(visits).toHaveLength(1);
        expect(visits[0]).toMatchObject({
            url: '/settings/agents',
            method: 'post',
            options: { data: { client: 'claude' } },
        });
        expect(
            within(
                screen.getByRole('group', { name: 'Code of step 2' }),
            ).getByText(`export MOTHTRAP_TOKEN='${VALUE}'`),
        ).toBeInTheDocument();
        expect(screen.getByText('claude mcp add')).toBeInTheDocument();
        expect(screen.getByText(/Your new token is in step 2/)).toHaveFocus();
        expect(
            screen.queryByRole('button', { name: /Make a token/ }),
        ).toBeNull();
    });

    it('waits for the agent, then says that it connected', () => {
        vi.useFakeTimers();
        const { rerender } = render(<Agents {...props} />);
        act(() => vi.advanceTimersByTime(4000));
        expect(router.reload).not.toHaveBeenCalled();

        makeToken('Claude Code');
        expect(
            screen.getByText(/Mothtrap waits for the agent/),
        ).toBeInTheDocument();
        act(() => vi.advanceTimersByTime(4000));
        expect(router.reload).toHaveBeenCalledTimes(1);

        rerender(
            <Agents
                {...props}
                agents={[
                    {
                        id: 7,
                        name: 'Claude Code',
                        last_used_at: '2026-12-26T10:00:00Z',
                    },
                ]}
            />,
        );
        expect(screen.getByText(/^Connected\./)).toBeInTheDocument();
        act(() => vi.advanceTimersByTime(10_000));
        expect(router.reload).toHaveBeenCalledTimes(1);
    });

    it('copies the token line only when it has a token', () => {
        render(<Agents {...props} />);
        expect(
            screen.queryByRole('button', { name: 'Copy the code of step 2' }),
        ).toBeNull();
        expect(
            screen.getByRole('button', { name: 'Copy the code of step 3' }),
        ).toBeInTheDocument();

        makeToken('Claude Code');
        expect(
            screen.getByRole('button', { name: 'Copy the code of step 2' }),
        ).toBeInTheDocument();
    });

    it('gives each agent its own token and its own state', () => {
        const { rerender } = render(<Agents {...props} />);
        makeToken('Claude Code');
        rerender(<Agents {...props} agents={[used(7, 'Claude Code')]} />);
        expect(screen.getByText(/^Connected\./)).toBeInTheDocument();

        openTab('Codex');
        expect(screen.queryByText(/^Connected\./)).toBeNull();
        expect(screen.queryByText(new RegExp(VALUE.slice(2)))).toBeNull();
        makeToken('Codex', 8, '8|ghijkl');
        expect(visits.at(-1)?.options.data).toEqual({ client: 'codex' });
        expect(
            screen.getByText("export MOTHTRAP_TOKEN='8|ghijkl'"),
        ).toBeInTheDocument();
        expect(
            screen.getByText(/Mothtrap waits for the agent/),
        ).toBeInTheDocument();

        openTab('Claude Code');
        expect(screen.getByText(/^Connected\./)).toBeInTheDocument();
        expect(
            screen.getByText(`export MOTHTRAP_TOKEN='${VALUE}'`),
        ).toBeInTheDocument();
        expect(
            screen.getByText(/Your new token is in step 2/),
        ).not.toHaveFocus();
    });

    it('says what to do after one minute, and stops after five', () => {
        vi.useFakeTimers();
        // Each request ends at once, so the next one can start.
        vi.mocked(router.reload).mockImplementation((options) => {
            options.onFinish?.();
        });
        render(<Agents {...props} />);
        makeToken('Claude Code');
        act(() => vi.advanceTimersByTime(59_000));
        expect(screen.queryByText('claude mcp list')).toBeNull();
        act(() => vi.advanceTimersByTime(2000));
        expect(screen.getByText('claude mcp list')).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Check again' }),
        ).toBeNull();

        act(() => vi.advanceTimersByTime(5 * 60_000));
        const calls = vi.mocked(router.reload).mock.calls.length;
        expect(calls).toBeGreaterThan(50);
        act(() => vi.advanceTimersByTime(60_000));
        expect(router.reload).toHaveBeenCalledTimes(calls);

        fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
        expect(router.reload).toHaveBeenCalledTimes(calls + 1);
        expect(screen.getByText('claude mcp list')).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Check again' }),
        ).toBeNull();
        act(() => vi.advanceTimersByTime(4000));
        expect(router.reload).toHaveBeenCalledTimes(calls + 2);
    });

    it('checks nothing in a hidden tab', () => {
        vi.useFakeTimers();
        const hidden = vi.spyOn(document, 'hidden', 'get');
        hidden.mockReturnValue(true);
        render(<Agents {...props} />);
        makeToken('Claude Code');
        act(() => vi.advanceTimersByTime(30_000));
        expect(router.reload).not.toHaveBeenCalled();
        hidden.mockRestore();
    });
});
