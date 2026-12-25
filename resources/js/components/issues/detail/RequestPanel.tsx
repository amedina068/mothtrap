import type { ReactNode } from 'react';

import { KeyValueTable } from '@/components/common/KeyValueTable';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { SafeLink } from '@/components/issues/detail/SafeLink';
import type { EventContextData, Row } from '@/lib/event-context';
import { asText } from '@/lib/format';
import type { IssueDetail, RequestInfo } from '@/types/issues';

const NO_REQUEST: RequestInfo = {
    method: null,
    url: null,
    query_string: null,
    query: [],
    headers: {},
    cookies: {},
    data: null,
    env: {},
};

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
 * The HTTP request of the event, with its route and its action. Only an
 * `http` or `https` URL is a link. A part with no data does not show, and
 * the section does not show for an event with no request.
 */
export function RequestPanel({
    detail,
    context,
}: {
    detail: IssueDetail;
    context: EventContextData;
}) {
    const request = detail.request ?? NO_REQUEST;
    const route = detail.laravel?.route;
    const method = asText(request.method) ?? asText(route?.method);
    const url = asText(request.url) ?? asText(route?.url);
    const summary: Row[] = [];

    if (method) {
        summary.push(['Method', method]);
    }

    if (url) {
        summary.push(['URL', <SafeLink key="url" href={url} />]);
    }

    summary.push(...context.route);

    if (detail.request === null && context.route.length === 0) {
        return null;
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

/** The queue job or the console command of the event. */
export function TaskPanel({ context }: { context: EventContextData }) {
    const task = context.task;

    return task ? (
        <DeferredSection
            title={task.title}
            errorTitle={`The ${task.title.toLowerCase()} did not show.`}
        >
            {() => <KeyValueTable plainKeys data={task.rows} />}
        </DeferredSection>
    ) : null;
}
