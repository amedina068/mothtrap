import { fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { DeferredSection } from '@/components/issues/detail/DeferredSection';

// The mock proves the slots only. The e2e spec covers the real Inertia
// contract (`deferredProps` and `rescuedProps`).
const reload = vi.fn();
let deferredState: 'loading' | 'loaded' | 'rescued' = 'loaded';

vi.mock('@inertiajs/react', () => ({
    router: { reload: (options: unknown) => reload(options) },
    Deferred: ({
        children,
        fallback,
        rescue,
    }: {
        children: () => ReactNode;
        fallback: ReactNode;
        rescue: (slot: { reloading: boolean }) => ReactNode;
    }) =>
        deferredState === 'loading'
            ? fallback
            : deferredState === 'rescued'
              ? rescue({ reloading: false })
              : children(),
}));

afterEach(() => {
    vi.restoreAllMocks();
    reload.mockClear();
    deferredState = 'loaded';
});

function renderSection(children: () => ReactNode, data?: string[]) {
    render(
        <DeferredSection
            title="Events over time"
            errorTitle="The event chart did not load."
            data={data}
            actions={<button type="button">Copy the trace</button>}
        >
            {children}
        </DeferredSection>,
    );
}

describe('DeferredSection', () => {
    it('names the section with its h2 and shows the actions', () => {
        renderSection(() => <p>12 events</p>);

        expect(
            screen.getByRole('region', { name: 'Events over time' }),
        ).toHaveTextContent('12 events');
        expect(
            screen.getByRole('heading', { level: 2, name: 'Events over time' }),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Copy the trace' }),
        ).toBeInTheDocument();
    });

    it('shows a skeleton while the deferred props load', () => {
        deferredState = 'loading';
        renderSection(() => <p>12 events</p>, ['chart']);

        expect(screen.getByRole('status')).toHaveTextContent(
            'Loading events over time',
        );
        expect(screen.queryByText('12 events')).not.toBeInTheDocument();
    });

    it('reloads only its props when a rescued prop is tried again', () => {
        deferredState = 'rescued';
        renderSection(() => <p>12 events</p>, ['chart']);

        expect(screen.getByRole('alert')).toHaveTextContent(
            'The event chart did not load.',
        );
        fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
        expect(reload).toHaveBeenCalledWith({ only: ['chart'] });
    });

    it('keeps a render error inside the section and renders it again', () => {
        vi.spyOn(console, 'error').mockImplementation(() => {});
        let broken = true;
        const Content = () => {
            if (broken) {
                throw new Error('bad event data');
            }

            return <p>12 events</p>;
        };

        renderSection(() => <Content />);
        expect(screen.getByRole('alert')).toHaveTextContent(
            'The event chart did not load.',
        );

        broken = false;
        fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
        expect(screen.getByText('12 events')).toBeInTheDocument();
        expect(reload).not.toHaveBeenCalled();
    });
});
