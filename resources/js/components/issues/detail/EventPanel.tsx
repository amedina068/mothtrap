import { KeyValueTable } from '@/components/common/KeyValueTable';
import { Time } from '@/components/common/Time';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { asText } from '@/lib/format';
import type { EventSummary } from '@/types/issues';

function joined(values: unknown[], separator: string): string | null {
    return values.map(asText).filter(Boolean).join(separator) || null;
}

/**
 * The message of the event. The template shows when the SDK sent the
 * message before it filled in the values. Both are SDK data, so they
 * render as text.
 */
export function EventMessage({ event }: { event: EventSummary }) {
    const message = asText(event.message);
    const template = asText(event.message_template);

    if (!message) {
        return null;
    }

    return (
        <DeferredSection title="Message" errorTitle="The message did not show.">
            {() => (
                <div className="flex flex-col gap-2">
                    <p className="font-mono text-[0.8125rem] break-words whitespace-pre-wrap text-foreground">
                        {message}
                    </p>
                    {template && template !== message && (
                        <p className="break-words text-muted-foreground sm:text-sm">
                            Template:{' '}
                            <code className="font-mono text-[0.8125rem] whitespace-pre-wrap">
                                {template}
                            </code>
                        </p>
                    )}
                </div>
            )}
        </DeferredSection>
    );
}

/** The stored protocol names that the page shows with another label. */
const PROTOCOL_LABELS = new Map<unknown, string>([
    // Protocol v1 had the name "rustybar". The stored events and the API keep it.
    ['rustybar', 'mothtrap'],
]);

/** The "Source" row: the protocol and the route that received the event. */
export function sourceText(source: EventSummary['source']): string | null {
    if (!source) {
        return null;
    }

    const protocol = PROTOCOL_LABELS.get(source.protocol) ?? source.protocol;

    return joined([protocol, source.endpoint], ' / ');
}

/** The facts that the SDK sent about the event, and where it came in. */
export function EventPanel({ event }: { event: EventSummary }) {
    const fingerprint = Array.isArray(event.fingerprint)
        ? joined(event.fingerprint, ', ')
        : asText(event.fingerprint);
    const rows: [string, unknown][] = [
        ['Platform', event.platform],
        ['Level', event.level],
        ['Transaction', event.transaction],
        ['Server', event.server_name],
        ['Logger', event.logger],
        [
            'Occurred at',
            event.occurred_at && (
                <Time key="occurred" value={event.occurred_at} format="local" />
            ),
        ],
        [
            'Received at',
            <Time key="received" value={event.received_at} format="local" />,
        ],
        ['Fingerprint', fingerprint],
        ['SDK', event.sdk && joined([event.sdk.name, event.sdk.version], ' ')],
        ['Source', sourceText(event.source)],
    ];

    return (
        <DeferredSection
            title="Event details"
            errorTitle="The event details did not show."
        >
            {() => (
                <KeyValueTable
                    plainKeys
                    data={rows.filter(
                        ([, value]) =>
                            value !== null &&
                            value !== undefined &&
                            value !== '',
                    )}
                />
            )}
        </DeferredSection>
    );
}
