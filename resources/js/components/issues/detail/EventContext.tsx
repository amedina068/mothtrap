import { CopyButton } from '@/components/common/CopyButton';
import { KeyValueTable } from '@/components/common/KeyValueTable';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { hasEntries, Part } from '@/components/issues/detail/RequestPanel';
import type { IssueDetail } from '@/types/issues';

/** The event as JSON for "Copy the event JSON": the data the page shows. */
export function eventJson(detail: IssueDetail): string {
    return JSON.stringify(
        {
            event: detail.event,
            exceptions: detail.exceptions,
            breadcrumbs: detail.breadcrumbs,
            user: detail.user,
            request: detail.request,
            contexts: detail.contexts,
        },
        null,
        2,
    );
}

/**
 * The user, the additional data, the event tags and the contexts that the
 * SDK sent. Each part has a heading. A part with no data does not show.
 */
export function EventContext({ detail }: { detail: IssueDetail }) {
    const event = detail.event;

    if (event === null) {
        return null;
    }

    const contexts = Object.entries(detail.contexts ?? {}).filter(([, value]) =>
        hasEntries(value),
    );
    const parts = [
        hasEntries(detail.user),
        hasEntries(event.tags),
        hasEntries(event.extra),
        contexts.length > 0,
    ];

    return (
        <DeferredSection
            title="Event context"
            errorTitle="The event context did not show."
            actions={
                <CopyButton
                    value={eventJson(detail)}
                    label="Copy the event JSON"
                    showLabel
                />
            }
        >
            {() =>
                parts.some(Boolean) ? (
                    <div className="flex flex-col gap-4">
                        {hasEntries(detail.user) && (
                            <Part title="User">
                                <KeyValueTable data={detail.user} />
                            </Part>
                        )}
                        {hasEntries(event.tags) && (
                            <Part title="Event tags">
                                <KeyValueTable data={event.tags} />
                            </Part>
                        )}
                        {hasEntries(event.extra) && (
                            <Part title="Additional data">
                                <KeyValueTable data={event.extra} />
                            </Part>
                        )}
                        {contexts.map(([name, value]) => (
                            <Part key={name} title={`Context: ${name}`}>
                                <KeyValueTable
                                    data={value as Record<string, unknown>}
                                />
                            </Part>
                        ))}
                    </div>
                ) : (
                    <p className="text-muted-foreground sm:text-sm">
                        The SDK sent no user, tags or context with this event.
                    </p>
                )
            }
        </DeferredSection>
    );
}
