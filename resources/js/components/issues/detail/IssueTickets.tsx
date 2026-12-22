import { Link } from '@inertiajs/react';
import { ChevronDown, Link2, Ticket, Unlink } from 'lucide-react';
import { useState } from 'react';

import {
    CreateTicketDialog,
    LinkTicketDialog,
} from '@/components/issues/detail/TicketDialogs';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useMutation } from '@/hooks/use-mutation';
import { TOUCH } from '@/lib/touch';
import { index as integrationsIndex } from '@/routes/integrations';
import { destroy as destroyTicket } from '@/routes/projects/issues/tickets';
import type {
    IssueTicket,
    TicketProviderItem,
    TicketProviders,
} from '@/types/issues';

/** The URL of a ticket when it is an `https` URL, else null. */
export function ticketHref(url: string): string | null {
    try {
        return new URL(url).protocol === 'https:' ? url : null;
    } catch {
        return null;
    }
}

type IssueTicketsProps = {
    projectId: number;
    issueId: number;
    tickets: IssueTicket[];
    /** Deferred: absent until it loads, and after a failure. */
    providers?: TicketProviders;
    canUpdate: boolean;
};

/**
 * The tickets of the issue as links, with Unlink, and the "Create ticket"
 * menu and "Link a ticket". A member sees only the connected providers.
 * With no provider, an admin sees one item that opens the Integrations
 * page, and a member sees no "Create ticket" button.
 */
export function IssueTickets({
    projectId,
    issueId,
    tickets,
    providers,
    canUpdate,
}: IssueTicketsProps) {
    const { run, processing } = useMutation();
    const [creating, setCreating] = useState<TicketProviderItem | null>(null);
    const [linking, setLinking] = useState(false);
    const items = providers?.providers ?? [];
    const showCreate = items.length > 0 || providers?.can_connect === true;

    if (tickets.length === 0 && !canUpdate) {
        return null;
    }

    const unlink = (ticket: IssueTicket) =>
        run(
            `unlink-${ticket.id}`,
            destroyTicket({
                project: projectId,
                issue: issueId,
                ticket: ticket.id,
            }),
            { preserveState: true },
        );

    return (
        <div
            role="group"
            aria-label="Tickets"
            className="flex flex-wrap items-center gap-2 text-sm"
        >
            {tickets.map((ticket) => {
                const href = ticketHref(ticket.url);

                return (
                    <span
                        key={ticket.id}
                        className="inline-flex items-center gap-1 rounded-md bg-muted px-2 py-0.5"
                    >
                        <Ticket
                            aria-hidden
                            className="size-3.5 text-muted-foreground"
                        />
                        {href ? (
                            <a
                                href={href}
                                target="_blank"
                                rel="noopener noreferrer"
                                title={ticket.title}
                                className="rounded-sm font-mono text-foreground underline underline-offset-2 focus-ring"
                            >
                                {ticket.external_key}
                            </a>
                        ) : (
                            <span className="font-mono">
                                {ticket.external_key}
                            </span>
                        )}
                        {canUpdate && (
                            <Button
                                size="icon"
                                variant="ghost"
                                className="size-6"
                                aria-label={`Unlink ${ticket.external_key}`}
                                title="Unlink. The ticket stays open."
                                loading={processing(`unlink-${ticket.id}`)}
                                disabled={processing(`unlink-${ticket.id}`)}
                                onClick={() => unlink(ticket)}
                            >
                                <Unlink />
                            </Button>
                        )}
                    </span>
                );
            })}

            {canUpdate && showCreate && (
                <DropdownMenu modal={false}>
                    <DropdownMenuTrigger asChild>
                        <Button size="sm" variant="outline" className={TOUCH}>
                            <Ticket /> Create ticket <ChevronDown />
                        </Button>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="start" className="w-72">
                        {items.map((item) => (
                            <DropdownMenuItem
                                key={item.provider}
                                disabled={!item.available}
                                onSelect={() => setCreating(item)}
                            >
                                <div className="grid">
                                    <span>{item.label}</span>
                                    <span className="text-xs text-muted-foreground">
                                        {item.available
                                            ? item.target
                                            : item.reason}
                                    </span>
                                </div>
                            </DropdownMenuItem>
                        ))}
                        {items.length === 0 && (
                            <DropdownMenuItem asChild>
                                <Link href={integrationsIndex()}>
                                    Connect GitHub or Linear on the Integrations
                                    page.
                                </Link>
                            </DropdownMenuItem>
                        )}
                    </DropdownMenuContent>
                </DropdownMenu>
            )}

            {canUpdate && (
                <Button
                    size="sm"
                    variant="outline"
                    className={TOUCH}
                    onClick={() => setLinking(true)}
                >
                    <Link2 /> Link a ticket
                </Button>
            )}

            {providers && (
                <CreateTicketDialog
                    projectId={projectId}
                    issueId={issueId}
                    provider={creating}
                    draft={providers.draft}
                    onClose={() => setCreating(null)}
                />
            )}
            <LinkTicketDialog
                projectId={projectId}
                issueId={issueId}
                open={linking}
                onOpenChange={setLinking}
            />
        </div>
    );
}
