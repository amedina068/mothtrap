import type { Errors } from '@inertiajs/core';
import { useState, type FormEvent } from 'react';

import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { validationErrorMessage } from '@/lib/http-errors';

/** The error of the date input after the server refuses a mute. */
export function muteUntilError(errors: Errors): string {
    return errors.muted_until
        ? 'Choose a time in the future.'
        : validationErrorMessage(errors);
}

type MuteUntilDialogProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    /** While true, the dialog cannot close and Mute shows a spinner. */
    processing: boolean;
    /** The error of the date. */
    error?: string;
    /** Gets the end of the mute as an ISO time. */
    onSubmit: (mutedUntil: string) => void;
    /** The dialog has no trigger, so the page moves the focus on close. */
    onCloseAutoFocus: (event: Event) => void;
};

type MuteUntilFormProps = Pick<
    MuteUntilDialogProps,
    'processing' | 'error' | 'onSubmit'
> & { onCancel: () => void };

function MuteUntilForm({
    processing,
    error,
    onSubmit,
    onCancel,
}: MuteUntilFormProps) {
    const [value, setValue] = useState('');

    const submit = (event: FormEvent) => {
        event.preventDefault();
        onSubmit(new Date(value).toISOString());
    };

    return (
        <form className="grid gap-4" onSubmit={submit}>
            <Field
                name="muted_until"
                label="End of the mute"
                type="datetime-local"
                value={value}
                onChange={(event) => setValue(event.target.value)}
                error={error}
                required
            />
            <DialogFooter>
                <Button
                    type="button"
                    variant="outline"
                    disabled={processing}
                    onClick={onCancel}
                >
                    Cancel
                </Button>
                <Button type="submit" loading={processing} disabled={!value}>
                    Mute
                </Button>
            </DialogFooter>
        </form>
    );
}

/**
 * Asks for the end of a mute in the local time zone. The form unmounts when
 * the dialog closes, so the input is empty each time the dialog opens.
 */
export function MuteUntilDialog({
    open,
    onOpenChange,
    processing,
    error,
    onSubmit,
    onCloseAutoFocus,
}: MuteUntilDialogProps) {
    return (
        <Dialog
            open={open}
            onOpenChange={(next) => !processing && onOpenChange(next)}
        >
            <DialogContent
                className="sm:max-w-sm"
                onCloseAutoFocus={onCloseAutoFocus}
            >
                <DialogHeader>
                    <DialogTitle>Mute until a date</DialogTitle>
                    <DialogDescription>
                        The issue opens again at this time. The time is in your
                        time zone.
                    </DialogDescription>
                </DialogHeader>
                <MuteUntilForm
                    processing={processing}
                    error={error}
                    onSubmit={onSubmit}
                    onCancel={() => onOpenChange(false)}
                />
            </DialogContent>
        </Dialog>
    );
}
