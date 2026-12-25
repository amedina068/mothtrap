import { Link, router } from '@inertiajs/react';
import { ChevronDown, Ticket, Unlink } from 'lucide-react';
import type { ReactNode } from 'react';
import { useRef, useState } from 'react';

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
import { useDeferredProp } from '@/hooks/use-deferred-prop';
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

type IssueRef = { projectId: number; issueId: number };

/** The tickets of the issue as links, with "Unlink". */
export function TicketLinks({
    projectId,
    issueId,
    tickets,
    canUpdate,
}: IssueRef & { tickets: IssueTicket[]; canUpdate: boolean }) {
    const { run, processing } = useMutation();

    if (tickets.length === 0) {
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
        </div>
    );
}

/** One item of the menu: what it does, and one line about it. */
function ItemText({ title, note }: { title: string; note: ReactNode }) {
    return (
        <span className="grid">
            <span>{title}</span>{' '}
            <span className="text-xs text-muted-foreground">{note}</span>
        </span>
    );
}

type TicketMenuProps = IssueRef & {
    /** Undefined until they load. */
    providers?: TicketProviders;
    /** True when the server could not load them. */
    failed?: boolean;
};

/**
 * The "Ticket" menu: create a ticket in a connected tracker, or link a
 * ticket that exists. A link needs no tracker. With no tracker, an admin
 * also gets a link to the Integrations page.
 */
export function TicketMenu({
    projectId,
    issueId,
    providers,
    failed = false,
}: TicketMenuProps) {
    const trigger = useRef<HTMLButtonElement>(null);
    const [creating, setCreating] = useState<TicketProviderItem | null>(null);
    const [linking, setLinking] = useState(false);
    const items = providers?.providers ?? [];

    // The menu item that opened the dialog is gone. Focus the menu button.
    const onCloseAutoFocus = (event: Event) => {
        event.preventDefault();
        trigger.current?.focus();
    };

    return (
        <>
            <DropdownMenu modal={false}>
                <DropdownMenuTrigger asChild>
                    <Button
                        ref={trigger}
                        size="sm"
                        variant="outline"
                        className={TOUCH}
                    >
                        <Ticket /> Ticket <ChevronDown />
                    </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent
                    align="start"
                    collisionPadding={16}
                    className="w-72"
                >
                    {items.map((item) => (
                        <DropdownMenuItem
                            key={item.provider}
                            disabled={!item.available}
                            onSelect={() => setCreating(item)}
                        >
                            <ItemText
                                title={
                                    item.available
                                        ? `Create a ${item.label}`
                                        : item.label
                                }
                                note={
                                    item.available ? item.target : item.reason
                                }
                            />
                        </DropdownMenuItem>
                    ))}
                    {providers?.can_connect && items.length === 0 && (
                        <DropdownMenuItem asChild>
                            <Link href={integrationsIndex()}>
                                <ItemText
                                    title="Connect GitHub or Linear"
                                    note="Open the Integrations page"
                                />
                            </Link>
                        </DropdownMenuItem>
                    )}
                    {!providers && !failed && (
                        <DropdownMenuItem disabled>
                            <ItemText
                                title="Create a ticket"
                                note="Loading the connected trackers"
                            />
                        </DropdownMenuItem>
                    )}
                    {!providers && failed && (
                        <DropdownMenuItem
                            onSelect={() =>
                                router.reload({ only: TICKET_PROPS })
                            }
                        >
                            <ItemText
                                title="Try again"
                                note="The connected trackers did not load."
                            />
                        </DropdownMenuItem>
                    )}
                    <DropdownMenuItem onSelect={() => setLinking(true)}>
                        <ItemText
                            title="Link a ticket"
                            note="Paste the URL of a ticket that exists"
                        />
                    </DropdownMenuItem>
                </DropdownMenuContent>
            </DropdownMenu>

            {providers && (
                <CreateTicketDialog
                    projectId={projectId}
                    issueId={issueId}
                    provider={creating}
                    draft={providers.draft}
                    onClose={() => setCreating(null)}
                    onCloseAutoFocus={onCloseAutoFocus}
                />
            )}
            <LinkTicketDialog
                projectId={projectId}
                issueId={issueId}
                open={linking}
                onOpenChange={setLinking}
                onCloseAutoFocus={onCloseAutoFocus}
            />
        </>
    );
}

const TICKET_PROPS = ['ticketProviders'];

/**
 * The menu of the deferred prop `ticketProviders`. It is not in a
 * `<Deferred>`: the answer to a refused ticket has no deferred props, and
 * the open dialog must keep its text and show the error.
 */
export function DeferredTicketMenu({ providers, ...issue }: TicketMenuProps) {
    const { value, failed } = useDeferredProp(TICKET_PROPS[0], providers);

    return <TicketMenu {...issue} providers={value} failed={failed} />;
}
