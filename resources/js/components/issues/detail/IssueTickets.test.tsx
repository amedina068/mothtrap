import { fireEvent, render, screen } from '@testing-library/react';
import { useRef } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import {
    ticketHref,
    TicketLinks,
    TicketMenuButton,
    useTicketMenu,
} from '@/components/issues/detail/IssueTickets';
import { CreateTicketDialog } from '@/components/issues/detail/TicketDialogs';
import { resetInertiaMock, setRescuedProps } from '@/test/inertia-mock';
import type { IssueTicket, TicketProviders } from '@/types/issues';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

beforeEach(resetInertiaMock);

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

const ids = { projectId: 2, issueId: 7 };

/** The menu with its own button, as on a wide screen. */
function TicketMenu(props: {
    projectId: number;
    issueId: number;
    providers?: TicketProviders;
}) {
    const button = useRef<HTMLButtonElement>(null);
    const { items, dialogs } = useTicketMenu({ ...props, opener: button });

    return (
        <>
            <TicketMenuButton ref={button}>{items}</TicketMenuButton>
            {dialogs}
        </>
    );
}

function openMenu() {
    fireEvent.keyDown(screen.getByRole('button', { name: 'Ticket' }), {
        key: 'Enter',
    });
}

describe('TicketLinks', () => {
    it('gives "Unlink" a touch target of 40 px', () => {
        render(<TicketLinks {...ids} tickets={[ticket]} canUpdate />);

        expect(
            screen.getByRole('button', { name: 'Unlink acme/shop#57' }),
        ).toHaveClass('pointer-coarse:size-10');
    });

    it('shows a ticket as a link that opens in a new tab', () => {
        render(<TicketLinks {...ids} tickets={[ticket]} canUpdate />);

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
            <TicketLinks
                {...ids}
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
});

describe('TicketMenu', () => {
    it('lets a member link a ticket when no provider is connected', () => {
        render(<TicketMenu {...ids} providers={providers()} />);
        openMenu();

        expect(
            screen.getAllByRole('menuitem').map((item) => item.textContent),
        ).toEqual(['Link a ticket Paste the URL of a ticket that exists']);
    });

    it('links an admin to the integrations when no provider is connected', () => {
        render(
            <TicketMenu
                {...ids}
                providers={providers({ can_connect: true })}
            />,
        );
        openMenu();

        expect(
            screen.getAllByRole('menuitem').map((item) => item.textContent),
        ).toEqual([
            'Connect a ticket tracker Open the Integrations page',
            'Link a ticket Paste the URL of a ticket that exists',
        ]);
        expect(
            screen.getByRole('menuitem', { name: /^Connect/ }),
        ).toHaveAttribute('href', '/integrations');
    });

    it('creates a ticket and links a ticket from one menu', () => {
        render(
            <TicketMenu
                {...ids}
                providers={providers({ providers: [github] })}
            />,
        );
        openMenu();

        expect(
            screen.queryByRole('menuitem', { name: /^Connect/ }),
        ).not.toBeInTheDocument();
        fireEvent.click(
            screen.getByRole('menuitem', { name: /^Create a GitHub issue/ }),
        );
        expect(
            screen.getByRole('heading', { name: 'Create a GitHub issue' }),
        ).toBeInTheDocument();
    });

    it('opens the link dialog', () => {
        render(
            <TicketMenu
                {...ids}
                providers={providers({ providers: [github] })}
            />,
        );
        openMenu();
        fireEvent.click(
            screen.getByRole('menuitem', { name: /^Link a ticket/ }),
        );

        expect(screen.getByRole('dialog')).toBeInTheDocument();
    });
});

describe('TicketMenu with the deferred trackers', () => {
    const connected = providers({ providers: [github] });

    it('keeps the dialog and its text while the server loads the page again', () => {
        const { rerender } = render(
            <TicketMenu {...ids} providers={connected} />,
        );
        openMenu();
        fireEvent.click(
            screen.getByRole('menuitem', { name: /^Create a GitHub issue/ }),
        );
        fireEvent.change(screen.getByLabelText('Body'), {
            target: { value: 'My own words' },
        });

        // The answer to a POST does not have the deferred props.
        rerender(<TicketMenu {...ids} providers={undefined} />);
        expect(screen.getByLabelText('Body')).toHaveValue('My own words');

        rerender(<TicketMenu {...ids} providers={{ ...connected }} />);
        expect(screen.getByLabelText('Body')).toHaveValue('My own words');
    });

    it('links a ticket while the trackers load, and after a failure', () => {
        const { rerender } = render(
            <TicketMenu {...ids} providers={undefined} />,
        );
        openMenu();
        expect(
            screen.getAllByRole('menuitem').map((item) => item.textContent),
        ).toEqual([
            'Create a ticket Loading the connected trackers',
            'Link a ticket Paste the URL of a ticket that exists',
        ]);

        setRescuedProps(['ticketProviders']);
        rerender(<TicketMenu {...ids} providers={undefined} />);
        expect(
            screen.getAllByRole('menuitem').map((item) => item.textContent),
        ).toEqual([
            'Try again The connected trackers did not load.',
            'Link a ticket Paste the URL of a ticket that exists',
        ]);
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
