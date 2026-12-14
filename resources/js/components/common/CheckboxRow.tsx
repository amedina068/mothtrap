import type { ReactNode } from 'react';

import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';

type CheckboxRowProps = {
    id: string;
    label: ReactNode;
    checked: boolean;
    onChange: (checked: boolean) => void;
};

/** A checkbox with its label in one row of 40 px or more. */
export function CheckboxRow({
    id,
    label,
    checked,
    onChange,
}: CheckboxRowProps) {
    return (
        <div className="flex min-h-10 items-center gap-3">
            <Checkbox
                id={id}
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
}
