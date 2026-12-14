import type { ReactNode } from 'react';

import { KeyValueTable } from '@/components/common/KeyValueTable';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { SafeLink } from '@/components/issues/detail/SafeLink';
import { asText } from '@/lib/format';
import type { RequestInfo } from '@/types/issues';

export function hasEntries(value: unknown): value is Record<string, unknown> {
    return (
        typeof value === 'object' &&
        value !== null &&
        !Array.isArray(value) &&
        Object.keys(value).length > 0
    );
}

export function Part({
    title,
    children,
}: {
    title: string;
    children: ReactNode;
}) {
    return (
        <div className="flex min-w-0 flex-col gap-1">
            <h3 className="text-sm font-medium text-foreground">{title}</h3>
            {children}
        </div>
    );
}

/** The body of the request: a table for an object, else the text. */
function Body({ data }: { data: unknown }) {
    if (hasEntries(data)) {
        return <KeyValueTable data={data} />;
    }

    const text =
        typeof data === 'string' ? data : JSON.stringify(data, null, 2);

    return (
        <pre className="max-h-80 overflow-auto rounded-md bg-muted p-3 font-mono text-[0.8125rem] whitespace-pre-wrap text-foreground">
            {text}
        </pre>
    );
}

/**
 * The HTTP request of the event. Only an `http` or `https` URL is a link.
 * A part with no data does not show, and the section does not show for an
 * event with no request.
 */
export function RequestPanel({ request }: { request: RequestInfo | null }) {
    if (request === null) {
        return null;
    }

    const summary: [string, unknown][] = [];

    if (asText(request.method)) {
        summary.push(['Method', asText(request.method)]);
    }

    if (asText(request.url)) {
        summary.push(['URL', <SafeLink key="url" href={request.url} />]);
    }

    const hasBody =
        request.data !== null &&
        request.data !== undefined &&
        request.data !== '';

    return (
        <DeferredSection title="Request" errorTitle="The request did not show.">
            {() => (
                <div className="flex flex-col gap-4">
                    {summary.length > 0 && (
                        <KeyValueTable plainKeys data={summary} />
                    )}
                    {request.query.length > 0 && (
                        <Part title="Query">
                            <KeyValueTable data={request.query} />
                        </Part>
                    )}
                    {hasEntries(request.headers) && (
                        <Part title="Headers">
                            <KeyValueTable data={request.headers} />
                        </Part>
                    )}
                    {hasEntries(request.cookies) && (
                        <Part title="Cookies">
                            <KeyValueTable data={request.cookies} />
                        </Part>
                    )}
                    {hasBody && (
                        <Part title="Body">
                            <Body data={request.data} />
                        </Part>
                    )}
                    {hasEntries(request.env) && (
                        <Part title="Environment">
                            <KeyValueTable data={request.env} />
                        </Part>
                    )}
                </div>
            )}
        </DeferredSection>
    );
}
