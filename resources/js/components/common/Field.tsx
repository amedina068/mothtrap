import type { ComponentProps, ReactNode } from 'react';

import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';

type FieldProps = ComponentProps<'input'> & {
    /** The form name. It is also the id, unless `id` is set. */
    name: string;
    label: string;
    /** A short help text under the input. */
    hint?: string;
    /** The validation message of the server. */
    error?: string;
    /** An item at the end of the label row, for example a link. */
    labelAddon?: ReactNode;
};

/**
 * A labeled input. The hint and the error connect to the input with
 * `aria-describedby`, and an error sets `aria-invalid`.
 */
export function Field({
    name,
    id = name,
    label,
    hint,
    error,
    labelAddon,
    ...input
}: FieldProps) {
    const hintId = hint ? `${id}-hint` : undefined;
    const errorId = error ? `${id}-error` : undefined;
    const describedBy = [hintId, errorId].filter(Boolean).join(' ');

    return (
        <div className="grid gap-2">
            {labelAddon ? (
                <div className="flex items-center justify-between gap-4">
                    <Label htmlFor={id}>{label}</Label>
                    {labelAddon}
                </div>
            ) : (
                <Label htmlFor={id}>{label}</Label>
            )}
            <Input
                id={id}
                name={name}
                aria-invalid={error ? true : undefined}
                aria-describedby={describedBy || undefined}
                {...input}
            />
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
