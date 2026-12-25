import type { ComponentProps, ReactNode } from 'react';

import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';

/** The props that a field gives to its control. */
export type FieldControlProps = {
    id: string;
    'aria-invalid': true | undefined;
    'aria-describedby': string | undefined;
};

export type FieldShellProps = {
    id: string;
    label: string;
    /** A short help text under the control. It can hold inline code. */
    hint?: ReactNode;
    /** The validation message of the server. */
    error?: string;
    /**
     * An item at the end of the label row, for example a link. It comes after
     * the control in the tab order, so Tab goes from field to field.
     */
    labelAddon?: ReactNode;
    children: (control: FieldControlProps) => ReactNode;
};

/**
 * The label, the hint and the error of one form control. The hint and the
 * error connect to the control with `aria-describedby`, and an error sets
 * `aria-invalid`. `Field` and `SelectField` use it.
 */
export function FieldShell({
    id,
    label,
    hint,
    error,
    labelAddon,
    children,
}: FieldShellProps) {
    const hintId = hint ? `${id}-hint` : undefined;
    const errorId = error ? `${id}-error` : undefined;
    const describedBy = [hintId, errorId].filter(Boolean).join(' ');

    return (
        <div className="grid gap-2">
            <div className="grid grid-cols-[1fr_auto] items-center gap-x-4 gap-y-2">
                <Label htmlFor={id}>{label}</Label>
                <div className="col-span-2 row-start-2 grid min-w-0">
                    {children({
                        id,
                        'aria-invalid': error ? true : undefined,
                        'aria-describedby': describedBy || undefined,
                    })}
                </div>
                {labelAddon && (
                    <div className="col-start-2 row-start-1">{labelAddon}</div>
                )}
            </div>
            {hint && (
                <p id={hintId} className="text-sm text-muted-foreground">
                    {hint}
                </p>
            )}
            {error && (
                <p id={errorId} className="text-sm text-destructive">
                    {error}
                </p>
            )}
        </div>
    );
}

type FieldProps = ComponentProps<'input'> &
    Omit<FieldShellProps, 'id' | 'children'> & {
        /** The form name. It is also the id, unless `id` is set. */
        name: string;
    };

/** A labeled input. */
export function Field({
    name,
    id = name,
    label,
    hint,
    error,
    labelAddon,
    ...input
}: FieldProps) {
    return (
        <FieldShell
            id={id}
            label={label}
            hint={hint}
            error={error}
            labelAddon={labelAddon}
        >
            {(control) => <Input name={name} {...control} {...input} />}
        </FieldShell>
    );
}
