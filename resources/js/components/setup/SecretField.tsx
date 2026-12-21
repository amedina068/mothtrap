import { useId, type ReactNode } from 'react';

import { CopyField } from '@/components/common/CopyButton';

type SecretFieldProps = {
    /** The name of the value, for example "Mothtrap browser key". */
    label: string;
    /** Null when the project has no such value. */
    value: string | null;
    /** Where the value goes, for example "@mothtrap/browser". */
    hint?: string;
    /** The text, and an optional action, when there is no value. */
    missing?: ReactNode;
};

/**
 * One connection value of a project: a key or a URL. The value
 * shows in a monospace field with a copy button.
 */
export function SecretField({
    label,
    value,
    hint,
    missing = 'Not available.',
}: SecretFieldProps) {
    const labelId = useId();

    return (
        <div
            role="group"
            aria-labelledby={labelId}
            className="flex flex-col gap-2"
        >
            <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
                <span
                    id={labelId}
                    className="text-sm font-medium text-foreground"
                >
                    {label}
                </span>
                {hint && (
                    <span className="font-mono text-xs text-muted-foreground">
                        {hint}
                    </span>
                )}
            </div>
            {value ? (
                <CopyField value={value} label={`Copy the ${label}`} />
            ) : (
                <div className="rounded-md border border-dashed border-input px-3 py-2.5 text-muted-foreground sm:text-sm">
                    {missing}
                </div>
            )}
        </div>
    );
}
