import { CopyButton } from '@/components/common/CopyButton';
import { KeyValueTable } from '@/components/common/KeyValueTable';
import { Time } from '@/components/common/Time';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { LongText } from '@/components/issues/detail/LongText';
import type { EventContextData } from '@/lib/event-context';
import { asText, formatBytes } from '@/lib/format';
import { shortRelease } from '@/lib/release';
import type { EventSummary, IssueDetail } from '@/types/issues';

function joined(values: unknown[], separator: string): string | null {
    return values.map(asText).filter(Boolean).join(separator) || null;
}

/**
 * The message of the event, when the title of the page is another text. The
 * template shows when the SDK sent the message before it filled in the
 * values. Both are SDK data, so they render as text.
 */
export function EventMessage({
    event,
    heading,
}: {
    event: EventSummary;
    /** The title of the page. */
    heading: string;
}) {
    const text = asText(event.message);
    const message = text === heading ? null : text;
    const sent = asText(event.message_template);
    const template = sent === text ? null : sent;

    if (!text || (!message && !template)) {
        return null;
    }

    return (
        <DeferredSection title="Message" errorTitle="The message did not show.">
            {() => (
                <div className="flex flex-col gap-2">
                    {message && (
                        <LongText
                            text={message}
                            name="message"
                            className="font-mono text-[0.8125rem] text-foreground"
                        />
                    )}
                    {template && (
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

function protocolLabel(protocol: string | undefined): string | undefined {
    return PROTOCOL_LABELS.get(protocol) ?? protocol;
}

/** The "Source" row: the protocol and the route that received the event. */
export function sourceText(source: EventSummary['source']): string | null {
    return source
        ? joined([protocolLabel(source.protocol), source.endpoint], ' / ')
        : null;
}

/** The event as JSON for "Copy the event JSON": the data the page shows. */
export function eventJson(detail: IssueDetail): string {
    const { event } = detail;
    const source = event?.source;

    return JSON.stringify(
        {
            event: source?.protocol
                ? {
                      ...event,
                      source: {
                          ...source,
                          protocol: protocolLabel(source.protocol),
                      },
                  }
                : event,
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

/** `POST /checkout/{order}` is the method and the route of "Request". */
function transactionIsShown(
    detail: IssueDetail,
    event: EventSummary,
    { shows }: EventContextData,
): boolean {
    const transaction = event.transaction ?? '';
    const method = asText(detail.request?.method);

    return (
        shows(transaction) ||
        (method !== null &&
            transaction.startsWith(`${method} `) &&
            shows(transaction.slice(method.length + 1)))
    );
}

function rawRows(
    detail: IssueDetail,
    event: EventSummary,
    context: EventContextData,
): [string, unknown][] {
    return [
        [
            'Event ID',
            <span
                key="id"
                className="-my-1.5 inline-flex max-w-full items-center"
            >
                <code className="min-w-0 break-all">{event.event_id}</code>
                <CopyButton value={event.event_id} label="Copy the event ID" />
            </span>,
        ],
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
        [
            'Release',
            event.release && shortRelease(event.release) !== event.release
                ? event.release
                : null,
        ],
        ['Size', formatBytes(event.payload_size)],
        ['Level', event.level === detail.issue.level ? null : event.level],
        ['Platform', event.platform],
        [
            'Transaction',
            transactionIsShown(detail, event, context)
                ? null
                : event.transaction,
        ],
        ['Server', event.server_name],
        ['Logger', event.logger],
        ['Dist', event.dist],
        [
            'Fingerprint',
            Array.isArray(event.fingerprint)
                ? joined(event.fingerprint, ', ')
                : asText(event.fingerprint),
        ],
        ['SDK', event.sdk && joined([event.sdk.name, event.sdk.version], ' ')],
        ['Source', sourceText(event.source)],
    ];
}

/**
 * The facts about the stored event itself: its id, its times, its size, the
 * SDK that sent it and where it came in. A fact that the page shows above
 * is not in the list.
 */
export function RawEvent({
    detail,
    context,
}: {
    detail: IssueDetail;
    context: EventContextData;
}) {
    const event = detail.event;

    if (event === null) {
        return null;
    }

    return (
        <DeferredSection
            title="Raw event"
            errorTitle="The raw event did not show."
            actions={
                <CopyButton
                    value={eventJson(detail)}
                    label="Copy the event JSON"
                    showLabel
                />
            }
        >
            {() => (
                <KeyValueTable
                    plainKeys
                    data={rawRows(detail, event, context).filter(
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
