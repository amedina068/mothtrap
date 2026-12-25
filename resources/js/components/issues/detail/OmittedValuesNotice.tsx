import { Alert, AlertDescription } from '@/components/ui/alert';
import { formatNumber } from '@/lib/format';
import type { EventSummary } from '@/types/issues';

/**
 * The server does not send all the values of a very large event, so one event
 * cannot use all its memory. The page says so, because nothing disappears
 * with no notice.
 */
export function OmittedValuesNotice({ event }: { event: EventSummary }) {
    if (!event.omitted_values) {
        return null;
    }

    return (
        <Alert role="note">
            <AlertDescription>
                This event is too large to show in full. The page does not show{' '}
                {formatNumber(event.omitted_values)} of its values. Each list
                with more items says how many. The database keeps the complete
                event.
            </AlertDescription>
        </Alert>
    );
}
