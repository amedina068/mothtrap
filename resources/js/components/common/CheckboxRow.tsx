import type { ReactNode } from 'react';

import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';

type CheckboxRowProps = {
    id: string;
    label: ReactNode;
    /** A short help text under the label. */
    hint?: string;
    checked: boolean;
    onChange: (checked: boolean) => void;
};

/** A checkbox with its label in one row of 40 px or more. */
export function CheckboxRow({
    id,
    label,
    hint,
    checked,
    onChange,
}: CheckboxRowProps) {
    const row = (
        <div className="flex min-h-10 items-center gap-3">
            <Checkbox
                id={id}
                aria-describedby={hint ? `${id}-hint` : undefined}
                checked={checked}
                onCheckedChange={(value) => onChange(value === true)}
            />
            <Label
                htmlFor={id}
                className="min-w-0 flex-wrap font-normal wrap-anywhere"
            >
                {label}
            </Label>
        </div>
    );

    if (!hint) {
        return row;
    }

    return (
        <div>
            {row}
            <p id={`${id}-hint`} className="text-sm text-muted-foreground">
                {hint}
            </p>
        </div>
    );
}
