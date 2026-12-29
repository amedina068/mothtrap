import type { ReactNode } from 'react';

import { CheckboxRow } from '@/components/common/CheckboxRow';

type CheckboxListProps = {
    /** The start of each id. The error also uses it. */
    id: string;
    legend: string;
    /** A short help text under the legend. */
    hint?: ReactNode;
    items: { id: number; label: ReactNode }[];
    selected: number[];
    onChange: (selected: number[]) => void;
    /** The text when `items` is empty. */
    empty: ReactNode;
    error?: string;
};

/**
 * Some records with a checkbox each. A long list scrolls in its own area,
 * so the save button stays near.
 */
export function CheckboxList({
    id,
    legend,
    hint,
    items,
    selected,
    onChange,
    empty,
    error,
}: CheckboxListProps) {
    const hintId = hint ? `${id}-hint` : undefined;
    const errorId = error ? `${id}-error` : undefined;

    return (
        <fieldset
            className="flex min-w-0 flex-col gap-1"
            aria-describedby={
                [hintId, errorId].filter(Boolean).join(' ') || undefined
            }
        >
            <legend className="mb-1 text-sm font-medium">{legend}</legend>
            {hint && (
                <p id={hintId} className="text-sm text-muted-foreground">
                    {hint}
                </p>
            )}
            {items.length === 0 ? (
                <p className="text-sm text-muted-foreground">{empty}</p>
            ) : (
                <div className="-mx-1 max-h-72 overflow-y-auto px-1">
                    {items.map((item) => (
                        <CheckboxRow
                            key={item.id}
                            id={`${id}-${item.id}`}
                            label={item.label}
                            checked={selected.includes(item.id)}
                            onChange={(checked) =>
                                onChange(
                                    checked
                                        ? [...selected, item.id]
                                        : selected.filter(
                                              (other) => other !== item.id,
                                          ),
                                )
                            }
                        />
                    ))}
                </div>
            )}
            {error && (
                <p id={errorId} className="text-sm text-destructive">
                    {error}
                </p>
            )}
        </fieldset>
    );
}
