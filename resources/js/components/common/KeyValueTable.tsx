import type { ReactNode } from 'react';
import { isValidElement } from 'react';

import { stringify } from '@/lib/format';
import { cn } from '@/lib/utils';

type KeyValueTableProps = {
    /**
     * The rows. A value is SDK data and renders as text: JSON for an
     * object. A React element, for example `Time`, renders as it is.
     */
    data: Record<string, unknown> | [string, unknown][];
    /** The keys are labels in words, not code names. */
    plainKeys?: boolean;
};

function display(value: unknown): ReactNode {
    if (isValidElement(value)) {
        return value;
    }

    // The indent is on purpose: a nested object reads as lines, and the
    // value cell keeps the line breaks (`whitespace-pre-wrap`).
    return typeof value === 'object' && value !== null
        ? JSON.stringify(value, null, 2)
        : stringify(value);
}

/** A list of keys and values. Long values wrap and never widen the page. */
export function KeyValueTable({ data, plainKeys = false }: KeyValueTableProps) {
    const rows = Array.isArray(data) ? data : Object.entries(data);

    if (rows.length === 0) {
        return <p className="text-muted-foreground sm:text-sm">No data.</p>;
    }

    return (
        <dl className="divide-y divide-border text-[0.8125rem]">
            {rows.map(([key, value], index) => (
                <div
                    key={`${key}-${index}`}
                    className="grid gap-x-4 gap-y-0.5 py-1.5 sm:grid-cols-[minmax(7rem,12rem)_minmax(0,1fr)]"
                >
                    <dt
                        title={key}
                        className={cn(
                            'truncate text-muted-foreground',
                            !plainKeys && 'font-mono',
                        )}
                    >
                        {key}
                    </dt>
                    <dd
                        className={cn(
                            'min-w-0 font-mono break-words whitespace-pre-wrap text-foreground',
                            value === '[Filtered]' &&
                                'text-muted-foreground italic',
                        )}
                    >
                        {display(value)}
                    </dd>
                </div>
            ))}
        </dl>
    );
}
