import type { Errors } from '@inertiajs/core';
import { useState, type FormEvent } from 'react';

import { Field } from '@/components/common/Field';
import type { MuteInput } from '@/components/issues/MuteMenuItems';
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
import type { IssueStateChange } from '@/lib/issue-state';

type MuteForm = {
    title: string;
    description: string;
    field: string;
    label: string;
    type: 'datetime-local' | 'number';
    start: string;
    change: (value: string) => IssueStateChange;
};

const FORMS: Record<MuteInput, MuteForm> = {
    date: {
        title: 'Mute until a date',
        description:
            'The issue comes back at this time, and the alert rules can send an alert. The time is in your time zone.',
        field: 'muted_until',
        label: 'End of the mute',
        type: 'datetime-local',
        start: '',
        change: (value) => ({
            status: 'muted',
            muted_until: new Date(value).toISOString(),
        }),
    },
    events: {
        title: 'Mute until more events',
        description:
            'The issue comes back after this many more events, and the alert rules can send an alert.',
        field: 'mute_count',
        label: 'Number of events',
        type: 'number',
        start: '100',
        change: (value) => ({
            status: 'muted',
            mute_condition: 'events',
            mute_count: Number(value),
        }),
    },
};

/** The error of the input after the server refuses a mute. */
export function muteError(errors: Errors): string {
    if (errors.muted_until) {
        return 'Choose a time in the future.';
    }

    return errors.mute_count
        ? 'Enter a number from 1 to 1,000,000.'
        : validationErrorMessage(errors);
}

type MuteDialogProps = {
    /** What the dialog asks for. Null when it is closed. */
    input: MuteInput | null;
    onClose: () => void;
    /** While true, the dialog cannot close and Mute shows a spinner. */
    processing: boolean;
    error?: string;
    onSubmit: (change: IssueStateChange) => void;
    /** The dialog has no trigger, so the page moves the focus on close. */
    onCloseAutoFocus: (event: Event) => void;
};

type FormProps = Pick<MuteDialogProps, 'processing' | 'error' | 'onSubmit'> & {
    form: MuteForm;
    onCancel: () => void;
};

function Form({ form, processing, error, onSubmit, onCancel }: FormProps) {
    const [value, setValue] = useState(form.start);

    const submit = (event: FormEvent) => {
        event.preventDefault();

        if (value && !processing) {
            onSubmit(form.change(value));
        }
    };

    return (
        <form noValidate className="grid gap-4" onSubmit={submit}>
            <Field
                name={form.field}
                label={form.label}
                type={form.type}
                inputMode={form.type === 'number' ? 'numeric' : undefined}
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
 * Asks for the end of a mute: a date in the local time zone, or a number of
 * events. The form unmounts when the dialog closes, so it starts again each
 * time that the dialog opens.
 */
export function MuteDialog({
    input,
    onClose,
    processing,
    error,
    onSubmit,
    onCloseAutoFocus,
}: MuteDialogProps) {
    // The words stay while the dialog animates out.
    const [shown, setShown] = useState<MuteInput>(input ?? 'date');

    if (input !== null && input !== shown) {
        setShown(input);
    }

    const form = FORMS[shown];

    return (
        <Dialog
            open={input !== null}
            onOpenChange={(open) => !open && !processing && onClose()}
        >
            <DialogContent
                className="sm:max-w-sm"
                onCloseAutoFocus={onCloseAutoFocus}
            >
                <DialogHeader>
                    <DialogTitle>{form.title}</DialogTitle>
                    <DialogDescription>{form.description}</DialogDescription>
                </DialogHeader>
                <Form
                    key={shown}
                    form={form}
                    processing={processing}
                    error={error}
                    onSubmit={onSubmit}
                    onCancel={onClose}
                />
            </DialogContent>
        </Dialog>
    );
}
