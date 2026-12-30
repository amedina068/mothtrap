import { useState } from 'react';

import { KeyValueTable } from '@/components/common/KeyValueTable';
import { Time } from '@/components/common/Time';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { SafeLink } from '@/components/issues/detail/SafeLink';
import { Button } from '@/components/ui/button';
import { asText } from '@/lib/format';
import { cn } from '@/lib/utils';
import type { Breadcrumb } from '@/types/issues';

/** The newest breadcrumbs show first. Older ones wait behind a button. */
export const BREADCRUMB_LIMIT = 12;

const DOTS: Record<string, string> = {
    fatal: 'bg-destructive',
    critical: 'bg-destructive',
    error: 'bg-destructive',
    warning: 'bg-warning',
    info: 'bg-foreground/40',
    debug: 'bg-foreground/25',
};

/** A crumb time from the SDK: an ISO time, or seconds since 1970. */
function crumbTime(value: unknown): string | null {
    if (typeof value === 'number' && Number.isFinite(value)) {
        return new Date(value * 1000).toISOString();
    }

    return typeof value === 'string' && value !== '' ? value : null;
}

/** The one line of a crumb: the message, an HTTP call or a navigation. */
function Summary({ crumb }: { crumb: Breadcrumb }) {
    const message = asText(crumb.message);

    if (message) {
        return <>{message}</>;
    }

    const data = crumb.data ?? {};

    if (typeof data.url === 'string') {
        const method = asText(data.method);
        const status = asText(data.status_code);

        return (
            <>
                {method && `${method} `}
                <SafeLink href={data.url} />
                {status && ` [${status}]`}
            </>
        );
    }

    if (typeof data.to === 'string') {
        const from = asText(data.from);

        return (
            <>
                {from && `${from} to `}
                {data.to}
            </>
        );
    }

    return null;
}

function Crumb({ crumb }: { crumb: Breadcrumb }) {
    const [open, setOpen] = useState(false);
    const level = asText(crumb.level) ?? 'info';
    const label = asText(crumb.category) ?? asText(crumb.type) ?? 'default';
    const data = crumb.data;
    const hasData = data !== null && Object.keys(data).length > 0;

    return (
        <li className="relative grid grid-cols-[1.25rem_minmax(0,1fr)] gap-x-2 pb-3 last:pb-0">
            <span aria-hidden className="relative flex justify-center">
                <span className="absolute top-3 -bottom-3 w-px bg-border" />
                <span
                    className={cn(
                        'relative mt-1.5 size-2 rounded-full ring-2 ring-card',
                        DOTS[level] ?? DOTS.info,
                    )}
                />
            </span>
            <div className="flex min-w-0 flex-col gap-0.5">
                <div className="flex flex-wrap items-baseline gap-x-2 text-xs">
                    <span className="font-mono font-medium text-foreground">
                        {label}
                    </span>
                    {level !== 'info' && (
                        <span className="font-mono text-muted-foreground">
                            {level}
                        </span>
                    )}
                    <Time
                        value={crumbTime(crumb.timestamp)}
                        format="local"
                        fallback=""
                        className="ml-auto text-muted-foreground"
                    />
                </div>
                <p className="font-mono text-[0.8125rem] break-words whitespace-pre-wrap text-foreground">
                    <Summary crumb={crumb} />
                </p>
                {hasData && (
                    <div className="flex flex-col items-start gap-1">
                        <Button
                            variant="link"
                            size="sm"
                            className="h-auto p-0 text-xs"
                            aria-expanded={open}
                            onClick={() => setOpen((value) => !value)}
                        >
                            {open ? 'Hide the data' : 'Show the data'}
                        </Button>
                        {open && <KeyValueTable data={data} />}
                    </div>
                )}
            </div>
        </li>
    );
}

/**
 * The breadcrumbs of the event, oldest first, as an ordered list. The last
 * 12 show, and a button shows the older ones. The section does not show for
 * an event with no breadcrumbs. Crumb data renders as text.
 */
export function BreadcrumbTimeline({
    breadcrumbs,
}: {
    breadcrumbs: Breadcrumb[];
}) {
    const [expanded, setExpanded] = useState(false);

    if (breadcrumbs.length === 0) {
        return null;
    }

    const hidden = expanded
        ? 0
        : Math.max(0, breadcrumbs.length - BREADCRUMB_LIMIT);
    const visible = breadcrumbs.slice(hidden);

    return (
        <DeferredSection
            title={`Breadcrumbs (${breadcrumbs.length})`}
            errorTitle="The breadcrumbs did not show."
            actions={
                breadcrumbs.length > BREADCRUMB_LIMIT && (
                    <Button
                        variant="outline"
                        size="sm"
                        onClick={() => setExpanded((value) => !value)}
                    >
                        {expanded
                            ? `Show the last ${BREADCRUMB_LIMIT}`
                            : `Show all ${breadcrumbs.length}`}
                    </Button>
                )
            }
        >
            {() => (
                <ol className="flex flex-col" start={hidden + 1}>
                    {visible.map((crumb, index) => (
                        <Crumb key={hidden + index} crumb={crumb} />
                    ))}
                </ol>
            )}
        </DeferredSection>
    );
}
