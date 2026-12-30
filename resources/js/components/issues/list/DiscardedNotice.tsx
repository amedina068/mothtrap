import { Link } from '@inertiajs/react';

import { formatNumber } from '@/lib/format';
import { index as discardedIndex } from '@/routes/projects/discarded-groups';
import type { DiscardedTotals } from '@/types/issues';

type DiscardedNoticeProps = {
    projectId: number;
    /** Null when the project has no discarded error. */
    discarded: DiscardedTotals | null;
};

/**
 * Says that the list does not have some errors, because a person discarded
 * them. The link opens the page that stops a discard.
 */
export function DiscardedNotice({
    projectId,
    discarded,
}: DiscardedNoticeProps) {
    if (discarded === null) {
        return null;
    }

    const { groups, events } = discarded;

    return (
        <p className="text-sm text-muted-foreground">
            <Link
                href={discardedIndex(projectId)}
                className="rounded-sm font-medium text-foreground underline underline-offset-4 focus-ring"
            >
                {formatNumber(groups)} discarded{' '}
                {groups === 1 ? 'error' : 'errors'}
            </Link>{' '}
            {groups === 1 ? 'is' : 'are'} not in this list.{' '}
            {events === 0
                ? 'Mothtrap counts the next events and does not store them.'
                : `Mothtrap counted ${formatNumber(events)} ${events === 1 ? 'event and did not store it' : 'events and did not store them'}.`}
        </p>
    );
}
