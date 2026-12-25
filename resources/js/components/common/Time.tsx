import { useSyncExternalStore } from 'react';

import {
    Tooltip,
    TooltipContent,
    TooltipProvider,
    TooltipTrigger,
} from '@/components/ui/tooltip';
import { formatTime } from '@/lib/format';
import { cn } from '@/lib/utils';

/**
 * One clock for every relative time on the page. It ticks every 30 seconds
 * while at least one relative time is on the page, so a list of 100 rows
 * starts one timer, not 100.
 */
const TICK_MS = 30_000;
const listeners = new Set<() => void>();
let now = Date.now();
let timer: ReturnType<typeof setInterval> | undefined;

function subscribe(listener: () => void): () => void {
    if (listeners.size === 0) {
        timer = setInterval(() => {
            now = Date.now();
            listeners.forEach((notify) => notify());
        }, TICK_MS);
    }

    listeners.add(listener);

    return () => {
        listeners.delete(listener);

        if (listeners.size === 0) {
            clearInterval(timer);
            timer = undefined;
        }
    };
}

function readNow(): number {
    // With no timer, the clock is old. Refresh it, but at most once a second,
    // because React reads the value more than once in one render.
    if (timer === undefined && Math.abs(Date.now() - now) >= 1000) {
        now = Date.now();
    }

    return now;
}

function noSubscription(): () => void {
    return () => {};
}

function useNow(enabled: boolean): number {
    return useSyncExternalStore(
        enabled ? subscribe : noSubscription,
        enabled ? readNow : () => 0,
    );
}

type TimeProps = {
    /** An ISO 8601 time from the server, in UTC. */
    value: string | null | undefined;
    /**
     * "relative" for lists ("4m ago"), "local" for a detail view, "exact"
     * for the local time with no zone. The tooltip has the zone.
     */
    format?: 'relative' | 'local' | 'exact';
    /**
     * No tooltip and no tab stop, for a time that the page also shows in
     * full.
     */
    plain?: boolean;
    /** The text for a missing time. */
    fallback?: string;
    className?: string;
};

/**
 * A time from the server. The tooltip shows the full local time and the UTC
 * time. It opens on hover and on keyboard focus.
 */
export function Time({
    value,
    format = 'relative',
    plain = false,
    fallback = 'Never',
    className,
}: TimeProps) {
    const current = useNow(format !== 'local' && Boolean(value));
    const text = formatTime(value, format, current);

    if (!value || !text) {
        return (
            <span className={cn('text-muted-foreground', className)}>
                {fallback}
            </span>
        );
    }

    if (plain) {
        return <time dateTime={new Date(value).toISOString()}>{text}</time>;
    }

    return (
        <TooltipProvider delayDuration={300}>
            <Tooltip>
                <TooltipTrigger asChild>
                    <time
                        dateTime={new Date(value).toISOString()}
                        // The tooltip opens on focus, so the time is a tab stop.
                        // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
                        tabIndex={0}
                        className={cn(
                            'rounded-sm font-mono whitespace-nowrap tabular-nums focus-ring outline-none',
                            className,
                        )}
                    >
                        {text}
                    </time>
                </TooltipTrigger>
                <TooltipContent className="flex flex-col gap-0.5 font-mono tabular-nums">
                    {format === 'exact' && (
                        <span>{formatTime(value, 'relative', current)}</span>
                    )}
                    {format !== 'local' && (
                        <span>{formatTime(value, 'local')}</span>
                    )}
                    <span>{formatTime(value, 'utc')}</span>
                </TooltipContent>
            </Tooltip>
        </TooltipProvider>
    );
}
