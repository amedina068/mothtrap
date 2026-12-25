import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import {
    EventMessage,
    RawEvent,
    sourceText,
} from '@/components/issues/detail/RawEvent';
import { eventContext } from '@/lib/event-context';
import type { EventSummary, IssueDetail } from '@/types/issues';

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
        render(<EventMessage event={event} heading="Another title" />);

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
                heading="Another title"
            />,
        );

        expect(screen.queryByText(/Template:/)).not.toBeInTheDocument();
    });

    it('renders nothing for an event with no message', () => {
        const { container } = render(
            <EventMessage
                event={{ ...event, message: null }}
                heading="Another title"
            />,
        );

        expect(container).toBeEmptyDOMElement();
    });

    it('does not repeat the title of the page', () => {
        const { container, rerender } = render(
            <EventMessage
                event={{ ...event, message_template: null }}
                heading={String(event.message)}
            />,
        );
        expect(container).toBeEmptyDOMElement();

        rerender(
            <EventMessage event={event} heading={String(event.message)} />,
        );
        expect(screen.queryByText(String(event.message))).toBeNull();
        expect(screen.getByText(/^Template:/)).toBeInTheDocument();
    });
});

describe('RawEvent', () => {
    function renderRaw(overrides: Partial<EventSummary> = {}) {
        const detail = {
            event: { ...event, payload_size: 2048, ...overrides },
            issue: { level: 'warning' },
            contexts: {},
        } as unknown as IssueDetail;
        render(<RawEvent detail={detail} context={eventContext(detail)} />);
    }

    it('lists the event facts and leaves out the empty ones', () => {
        renderRaw();

        expect(
            screen.getAllByRole('term').map((term) => term.textContent),
        ).toEqual([
            'Event ID',
            'Received at',
            'Size',
            'Platform',
            'Server',
            'Fingerprint',
            'SDK',
        ]);
        expect(screen.getByText('{{ default }}, checkout')).toBeInTheDocument();
        expect(screen.getByText('mothtrap.php 0.4.0')).toBeInTheDocument();
        expect(screen.getByText('2.0 KB')).toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Copy the event ID' }),
        ).toBeInTheDocument();
        expect(document.querySelector('time')).toHaveAttribute(
            'datetime',
            '2026-12-12T09:30:00.000Z',
        );
    });

    it('shows a level that differs from the level of the issue', () => {
        renderRaw({ level: 'error' });

        expect(screen.getByText('Level')).toBeInTheDocument();
        expect(screen.getByText('error')).toBeInTheDocument();
    });

    it('shows the stored protocol rustybar as mothtrap', () => {
        renderRaw({ source: { protocol: 'rustybar', endpoint: 'batch' } });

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
