import { act, fireEvent, render, screen, within } from '@testing-library/react';
import type { ComponentProps, ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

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
        },
    ],
    firstPrompt: 'List my Mothtrap projects.',
    tokenPlace: '<token>',
    expiry: '90d',
    agents: [],
};

/** Clicks the button and gives the new token of the server. */
function makeToken(button: string): void {
    fireEvent.click(screen.getByRole('button', { name: button }));
    const { onFlash } = visits[0].options as {
        onFlash: (flash: object) => void;
    };
    act(() =>
        onFlash({ api_token: { id: 7, name: 'Claude Code', value: VALUE } }),
    );
}

describe('Agents', () => {
    beforeEach(resetInertiaMock);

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
        makeToken('Make a token for Claude Code');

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

        makeToken('Make a token for Claude Code');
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
        vi.useRealTimers();
    });
});
