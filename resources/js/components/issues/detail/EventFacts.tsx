import type { LucideIcon } from 'lucide-react';
import {
    Cog,
    Globe,
    Link2,
    Server,
    Tag,
    Terminal,
    UserRound,
} from 'lucide-react';
import type { ReactNode } from 'react';

import { ReleaseName } from '@/components/issues/ReleaseName';
import type { EventContextData } from '@/lib/event-context';
import { asText } from '@/lib/format';
import { shortCulprit } from '@/lib/issue-title';
import type { IssueDetail } from '@/types/issues';

/** The path of a URL. The full URL is in the tooltip and in "Request". */
function urlPath(url: string): string {
    try {
        return new URL(url).pathname;
    } catch {
        return url;
    }
}

type Fact = { label: string; icon: LucideIcon; full?: string; text: ReactNode };

function eventFacts(detail: IssueDetail, context: EventContextData): Fact[] {
    const { event, user, request } = detail;
    const facts: Fact[] = [];
    const id = asText(user?.id);
    const add = (label: string, icon: LucideIcon, full: string | null) =>
        full && facts.push({ label, icon, full, text: full });

    add(
        'User',
        UserRound,
        asText(user?.email) ??
            asText(user?.username) ??
            asText(user?.name) ??
            // A number with no name says nothing, so it gets its label.
            (id && `ID ${id}`) ??
            asText(user?.ip_address),
    );
    add(
        'Browser and system',
        Globe,
        [event?.client?.browser, event?.client?.os, event?.client?.device]
            .filter(Boolean)
            .join(' · '),
    );
    add('Environment', Server, asText(event?.environment));

    if (event?.release) {
        facts.push({
            label: 'Release',
            icon: Tag,
            text: <ReleaseName value={event.release} />,
        });
    }

    const task = context.task;
    const url = asText(request?.url) ?? asText(detail.laravel?.route?.url);

    if (task) {
        const name = asText(task.rows[0][1]) ?? '';
        facts.push({
            label: task.title,
            icon: task.title === 'Job' ? Cog : Terminal,
            full: name,
            text: shortCulprit(name),
        });
    } else if (url) {
        const method = asText(request?.method);
        facts.push({
            label: 'URL',
            icon: Link2,
            full: url,
            text: [method, urlPath(url)].filter(Boolean).join(' '),
        });
    }

    return facts;
}

/**
 * Who had the error, and where: one line of facts above the stack trace. A
 * fact that the event does not have does not show. The values are SDK data,
 * so they render as text.
 */
export function EventFacts({
    detail,
    context,
}: {
    detail: IssueDetail;
    context: EventContextData;
}) {
    const facts = eventFacts(detail, context);

    if (facts.length === 0) {
        return null;
    }

    return (
        <ul
            aria-label="Facts of the event"
            className="flex min-w-0 flex-wrap items-center gap-1.5"
        >
            {facts.map(({ label, icon: Icon, full, text }) => (
                <li
                    key={label}
                    title={full && `${label}: ${full}`}
                    className="inline-flex h-7 max-w-full min-w-0 items-center gap-1.5 rounded-md bg-muted px-2 text-sm text-foreground has-[button]:pr-0 sm:max-w-80"
                >
                    <Icon
                        aria-hidden
                        className="size-3.5 shrink-0 text-muted-foreground"
                    />
                    <span className="sr-only">{label} </span>
                    <span className="min-w-0 truncate">{text}</span>
                </li>
            ))}
        </ul>
    );
}
