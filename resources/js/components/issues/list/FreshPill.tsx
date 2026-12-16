import { RefreshCw } from 'lucide-react';

import { Button } from '@/components/ui/button';
import type { LivePoll } from '@/hooks/use-live-poll';

/** The server stops the count here, and the pill shows "100+". */
export const FRESH_LIMIT = 101;

/** "1 new event. Show it", "12 new events. Show them", "100+ new events. Show them". */
export function freshLabel(count: number): string {
    if (count >= FRESH_LIMIT) {
        return '100+ new events. Show them';
    }

    return count === 1
        ? '1 new event. Show it'
        : `${count} new events. Show them`;
}

type FreshPillProps = {
    /** The issues with a new event since the list loaded. */
    count: number;
    live: LivePoll;
    /** True while the list reloads after a click. */
    loading: boolean;
    onShow: () => void;
};

/**
 * Says that new events came in since the list loaded. The list never
 * reorders by itself: it reloads only when the user clicks the pill. The
 * live region announces the pill politely. After a failed poll, the pill
 * area says that live updates are paused and offers to resume them.
 */
export function FreshPill({ count, live, loading, onShow }: FreshPillProps) {
    return (
        <div aria-live="polite" className="flex justify-center empty:hidden">
            {live.status === 'error' ? (
                <div className="flex flex-wrap items-center justify-center gap-3">
                    <p className="text-muted-foreground sm:text-sm">
                        Live updates paused.
                    </p>
                    <Button variant="outline" size="sm" onClick={live.resume}>
                        Resume updates
                    </Button>
                </div>
            ) : (
                count > 0 && (
                    <Button
                        size="sm"
                        className="max-w-full rounded-full shadow-md motion-safe:animate-in motion-safe:fade-in"
                        loading={loading}
                        onClick={onShow}
                    >
                        {!loading && <RefreshCw />}
                        <span className="truncate">{freshLabel(count)}</span>
                    </Button>
                )
            )}
        </div>
    );
}
