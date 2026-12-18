import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import {
    IssueTickets,
    ticketHref,
} from '@/components/issues/detail/IssueTickets';
import { CreateTicketDialog } from '@/components/issues/detail/TicketDialogs';
import type { IssueTicket, TicketProviders } from '@/types/issues';

const ticket: IssueTicket = {
    id: 3,
    provider: 'github',
    external_key: 'acme/shop#57',
    url: 'https://github.com/acme/shop/issues/57',
    title: 'Card declined',
    linked: false,
    created_at: '2026-12-18T10:00:00Z',
};

const draft = {
    title: 'RuntimeException: Card declined',
    body: 'Mothtrap issue [MOTH-7](https://errors.example.com/projects/2/issues/7)',
};

const github = {
    provider: 'github',
    label: 'GitHub issue',
    target: 'acme/shop',
    available: true,
    reason: null,
};

function providers(overrides: Partial<TicketProviders> = {}): TicketProviders {
    return { providers: [], draft, can_connect: false, ...overrides };
}

describe('IssueTickets', () => {
    it('shows a ticket as a link that opens in a new tab', () => {
        render(
            <IssueTickets
                projectId={2}
                issueId={7}
                tickets={[ticket]}
                providers={providers()}
                canUpdate
            />,
        );

        const link = screen.getByRole('link', { name: 'acme/shop#57' });
        expect(link).toHaveAttribute(
            'href',
            'https://github.com/acme/shop/issues/57',
        );
        expect(link).toHaveAttribute('rel', 'noopener noreferrer');
        expect(
            screen.getByRole('button', { name: 'Unlink acme/shop#57' }),
        ).toBeInTheDocument();
    });

    it('shows a ticket URL that is not https as text', () => {
        render(
            <IssueTickets
                projectId={2}
                issueId={7}
                tickets={[
                    {
                        ...ticket,
                        external_key: '<img src=x onerror=alert(1)>',
                        url: 'javascript:alert(1)',
                    },
                ]}
                canUpdate={false}
            />,
        );

        expect(screen.queryByRole('link')).not.toBeInTheDocument();
        expect(
            screen.getByText('<img src=x onerror=alert(1)>'),
        ).toBeInTheDocument();
        expect(ticketHref('http://github.com/a/b/issues/1')).toBeNull();
        expect(ticketHref('not a url')).toBeNull();
    });

    it('hides Create ticket from a member when no provider is connected', () => {
        render(
            <IssueTickets
                projectId={2}
                issueId={7}
                tickets={[]}
                providers={providers()}
                canUpdate
            />,
        );

        expect(
            screen.queryByRole('button', { name: /Create ticket/ }),
        ).not.toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Link a ticket' }),
        ).toBeInTheDocument();
    });

    it('shows Create ticket to an admin and to a member with a provider', () => {
        const { rerender } = render(
            <IssueTickets
                projectId={2}
                issueId={7}
                tickets={[]}
                providers={providers({ can_connect: true })}
                canUpdate
            />,
        );
        expect(
            screen.getByRole('button', { name: /Create ticket/ }),
        ).toBeInTheDocument();

        rerender(
            <IssueTickets
                projectId={2}
                issueId={7}
                tickets={[]}
                providers={providers({ providers: [github] })}
                canUpdate
            />,
        );
        expect(
            screen.getByRole('button', { name: /Create ticket/ }),
        ).toBeInTheDocument();
    });
});

describe('CreateTicketDialog', () => {
    it('names the Linear team of a Linear issue', () => {
        render(
            <CreateTicketDialog
                projectId={2}
                issueId={7}
                provider={{
                    provider: 'linear',
                    label: 'Linear issue',
                    target: 'Engineering (ENG)',
                    available: true,
                    reason: null,
                }}
                draft={draft}
                onClose={() => {}}
            />,
        );

        expect(
            screen.getByRole('heading', { name: 'Create a Linear issue' }),
        ).toBeInTheDocument();
        expect(
            screen.getByText(
                /Mothtrap creates the ticket in Engineering \(ENG\)/,
            ),
        ).toBeInTheDocument();
    });

    it('starts with the draft and names the repository', () => {
        render(
            <CreateTicketDialog
                projectId={2}
                issueId={7}
                provider={github}
                draft={draft}
                onClose={() => {}}
            />,
        );

        expect(screen.getByLabelText('Title')).toHaveValue(draft.title);
        expect(screen.getByLabelText('Body')).toHaveValue(draft.body);
        expect(
            screen.getByText(/Mothtrap creates the ticket in acme\/shop/),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Create ticket' }),
        ).toBeEnabled();
    });
});
