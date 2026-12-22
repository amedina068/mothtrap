import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import {
    EventMessage,
    EventPanel,
    sourceText,
} from '@/components/issues/detail/EventPanel';
import type { EventSummary } from '@/types/issues';

const event = {
    event_id: 'c0ffee00-0000-4000-8000-000000000001',
    received_at: '2026-12-12T09:30:00Z',
    occurred_at: null,
    level: 'warning',
    platform: 'php',
    message: 'Retrying charge 4 of 5 for order 1042',
    message_template: 'Retrying charge %s of %s for order %s',
    transaction: null,
    server_name: 'web-1',
    logger: '',
    fingerprint: ['{{ default }}', 'checkout'],
    sdk: { name: 'mothtrap.php', version: '0.4.0' },
    source: null,
} as unknown as EventSummary;

describe('EventMessage', () => {
    it('shows the template when it differs from the message', () => {
        render(<EventMessage event={event} />);

        expect(
            screen.getByRole('heading', { level: 2, name: 'Message' }),
        ).toBeInTheDocument();
        expect(
            screen.getByText('Retrying charge 4 of 5 for order 1042'),
        ).toBeInTheDocument();
        expect(screen.getByText(/^Template:/)).toHaveTextContent(
            'Template: Retrying charge %s of %s for order %s',
        );
    });

    it('hides the template line when it is the message', () => {
        render(
            <EventMessage
                event={{ ...event, message_template: event.message }}
            />,
        );

        expect(screen.queryByText(/Template:/)).not.toBeInTheDocument();
    });

    it('renders nothing for an event with no message', () => {
        const { container } = render(
            <EventMessage event={{ ...event, message: null }} />,
        );

        expect(container).toBeEmptyDOMElement();
    });
});

describe('EventPanel', () => {
    it('lists the event facts and leaves out the empty ones', () => {
        render(<EventPanel event={event} />);

        expect(
            screen.getAllByRole('term').map((term) => term.textContent),
        ).toEqual([
            'Platform',
            'Level',
            'Server',
            'Received at',
            'Fingerprint',
            'SDK',
        ]);
        expect(screen.getByText('{{ default }}, checkout')).toBeInTheDocument();
        expect(screen.getByText('mothtrap.php 0.4.0')).toBeInTheDocument();
        expect(document.querySelector('time')).toHaveAttribute(
            'datetime',
            '2026-12-12T09:30:00.000Z',
        );
    });

    it('shows the stored protocol rustybar as mothtrap', () => {
        render(
            <EventPanel
                event={{
                    ...event,
                    source: { protocol: 'rustybar', endpoint: 'batch' },
                }}
            />,
        );

        expect(screen.getByText('mothtrap / batch')).toBeInTheDocument();
        expect(screen.queryByText(/rustybar/)).not.toBeInTheDocument();
    });
});

describe('sourceText', () => {
    it('gives the label mothtrap for the stored protocol rustybar', () => {
        expect(sourceText({ protocol: 'rustybar', endpoint: 'batch' })).toBe(
            'mothtrap / batch',
        );
    });

    it('keeps the other protocols as they are', () => {
        expect(sourceText({ protocol: 'sentry', endpoint: 'envelope' })).toBe(
            'sentry / envelope',
        );
        expect(sourceText({ protocol: 'rollbar', endpoint: 'item' })).toBe(
            'rollbar / item',
        );
        expect(sourceText({ endpoint: 'batch' })).toBe('batch');
    });

    it('gives null for an event with no source', () => {
        expect(sourceText(null)).toBeNull();
        expect(sourceText({})).toBeNull();
    });
});
