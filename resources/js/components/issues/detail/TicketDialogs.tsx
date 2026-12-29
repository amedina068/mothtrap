import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { useId } from 'react';

import { Field } from '@/components/common/Field';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import {
    link as linkTicket,
    store as storeTicket,
} from '@/routes/projects/issues/tickets';
import type { TicketProviderItem } from '@/types/issues';

/** The server limits of a ticket, in characters. */
export const TICKET_TITLE_MAX_LENGTH = 255;
export const TICKET_BODY_MAX_LENGTH = 65_000;

type IssueRef = { projectId: number; issueId: number };
type FocusProps = {
    /** Moves the focus after the dialog closes. */
    onCloseAutoFocus?: (event: Event) => void;
};

type CreateTicketDialogProps = IssueRef &
    FocusProps & {
        /** The provider of the menu item, or null when the dialog is closed. */
        provider: TicketProviderItem | null;
        draft: { title: string; body: string };
        onClose: () => void;
    };

/**
 * The title and the body of a new ticket. Both start with the draft of the
 * server, and the member can change both before the send. The form
 * unmounts when the dialog closes, so each open starts with the draft.
 */
export function CreateTicketDialog({
    provider,
    draft,
    onClose,
    onCloseAutoFocus,
    ...issue
}: CreateTicketDialogProps) {
    return (
        <Dialog
            open={provider !== null}
            onOpenChange={(open) => !open && onClose()}
        >
            <DialogContent
                className="sm:max-w-2xl"
                onCloseAutoFocus={onCloseAutoFocus}
            >
                {provider && (
                    <CreateTicketForm
                        {...issue}
                        provider={provider}
                        draft={draft}
                        onClose={onClose}
                    />
                )}
            </DialogContent>
        </Dialog>
    );
}

function CreateTicketForm({
    projectId,
    issueId,
    provider,
    draft,
    onClose,
}: IssueRef & {
    provider: TicketProviderItem;
    draft: { title: string; body: string };
    onClose: () => void;
}) {
    const id = useId();
    const form = useForm({
        provider: provider.provider,
        title: draft.title,
        body: draft.body,
    });

    const submit = (event: FormEvent) => {
        event.preventDefault();

        if (form.processing) {
            return;
        }

        form.submit(storeTicket({ project: projectId, issue: issueId }), {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onClose,
        });
    };

    return (
        <form className="grid gap-4" onSubmit={submit}>
            <DialogHeader>
                <DialogTitle>Create a {provider.label}</DialogTitle>
                <DialogDescription>
                    {provider.target
                        ? `Mothtrap creates the ticket in ${provider.target}. `
                        : ''}
                    Read the text before you send it. An error message can hold
                    personal data. Remove that data from the text.
                </DialogDescription>
            </DialogHeader>
            {form.errors.provider && (
                <Alert variant="destructive">
                    <AlertDescription>{form.errors.provider}</AlertDescription>
                </Alert>
            )}
            <Field
                name="title"
                label="Title"
                value={form.data.title}
                maxLength={TICKET_TITLE_MAX_LENGTH}
                onChange={(event) => form.setData('title', event.target.value)}
                error={form.errors.title}
                required
            />
            <div className="grid gap-2">
                <Label htmlFor={`${id}-body`}>Body</Label>
                <Textarea
                    id={`${id}-body`}
                    name="body"
                    rows={12}
                    maxLength={TICKET_BODY_MAX_LENGTH}
                    className="font-mono text-xs"
                    value={form.data.body}
                    aria-invalid={form.errors.body ? true : undefined}
                    aria-describedby={
                        form.errors.body ? `${id}-body-error` : undefined
                    }
                    onChange={(event) =>
                        form.setData('body', event.target.value)
                    }
                />
                {form.errors.body && (
                    <p
                        id={`${id}-body-error`}
                        className="text-sm text-destructive"
                    >
                        {form.errors.body}
                    </p>
                )}
            </div>
            <DialogFooter>
                <Button
                    type="button"
                    variant="outline"
                    disabled={form.processing}
                    onClick={onClose}
                >
                    Cancel
                </Button>
                <Button
                    type="submit"
                    loading={form.processing}
                    disabled={form.processing || form.data.title.trim() === ''}
                >
                    Create ticket
                </Button>
            </DialogFooter>
        </form>
    );
}

type LinkTicketDialogProps = IssueRef &
    FocusProps & {
        open: boolean;
        onOpenChange: (open: boolean) => void;
    };

/**
 * Saves the URL of a ticket that exists. Mothtrap does not call the
 * tracker for a link, so it works with no connected provider.
 */
export function LinkTicketDialog({
    open,
    onOpenChange,
    onCloseAutoFocus,
    ...issue
}: LinkTicketDialogProps) {
    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent
                className="sm:max-w-md"
                onCloseAutoFocus={onCloseAutoFocus}
            >
                {open && (
                    <LinkTicketForm
                        {...issue}
                        onClose={() => onOpenChange(false)}
                    />
                )}
            </DialogContent>
        </Dialog>
    );
}

function LinkTicketForm({
    projectId,
    issueId,
    onClose,
}: IssueRef & { onClose: () => void }) {
    const form = useForm({ url: '' });

    const submit = (event: FormEvent) => {
        event.preventDefault();

        if (form.processing) {
            return;
        }

        form.submit(linkTicket({ project: projectId, issue: issueId }), {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onClose,
        });
    };

    return (
        <form className="grid gap-4" onSubmit={submit}>
            <DialogHeader>
                <DialogTitle>Link a ticket</DialogTitle>
                <DialogDescription>
                    Paste the URL of a ticket in GitHub, Linear, Shortcut or
                    Jira. Mothtrap saves the link only. It does not change the
                    ticket.
                </DialogDescription>
            </DialogHeader>
            <Field
                name="url"
                label="Ticket URL"
                type="url"
                placeholder="https://github.com/acme/shop/issues/57"
                value={form.data.url}
                onChange={(event) => form.setData('url', event.target.value)}
                error={form.errors.url}
                required
            />
            <DialogFooter>
                <Button
                    type="button"
                    variant="outline"
                    disabled={form.processing}
                    onClick={onClose}
                >
                    Cancel
                </Button>
                <Button
                    type="submit"
                    loading={form.processing}
                    disabled={form.processing || form.data.url.trim() === ''}
                >
                    Link the ticket
                </Button>
            </DialogFooter>
        </form>
    );
}
