import { KeyValueTable } from '@/components/common/KeyValueTable';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { hasEntries, Part } from '@/components/issues/detail/RequestPanel';
import type { EventContextData } from '@/lib/event-context';
import { readableRows } from '@/lib/event-context';
import type { IssueDetail } from '@/types/issues';

/**
 * The user, the additional data, the event tags and the contexts that the
 * SDK sent. Each part has a heading. A part with no data does not show, and
 * a fact that "Request" or "Job" shows is not here again.
 */
export function EventContext({
    detail,
    context,
}: {
    detail: IssueDetail;
    context: EventContextData;
}) {
    const { event, user } = detail;

    if (event === null) {
        return null;
    }

    const { runtime, facts, parts } = context;
    const system = runtime !== null || facts.length > 0;
    const any =
        system ||
        parts.length > 0 ||
        [user, event.tags, event.extra].some(hasEntries);

    return (
        <DeferredSection
            title="Event context"
            errorTitle="The event context did not show."
        >
            {() =>
                any ? (
                    <div className="flex flex-col gap-4">
                        {hasEntries(user) && (
                            <Part title="User">
                                <KeyValueTable
                                    plainKeys
                                    data={readableRows(user)}
                                />
                            </Part>
                        )}
                        {system && (
                            <Part title="System">
                                {runtime && (
                                    <p className="py-1.5 font-mono text-[0.8125rem] break-words text-foreground">
                                        {runtime}
                                    </p>
                                )}
                                {facts.length > 0 && (
                                    <KeyValueTable plainKeys data={facts} />
                                )}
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
                        {parts.map(({ name, title, rows, known }) => (
                            <Part key={name} title={title}>
                                <KeyValueTable plainKeys={known} data={rows} />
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
