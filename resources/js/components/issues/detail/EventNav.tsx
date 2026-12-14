import { Link } from '@inertiajs/react';
import type { LucideIcon } from 'lucide-react';
import {
    ChevronLeft,
    ChevronRight,
    ChevronsLeft,
    ChevronsRight,
} from 'lucide-react';
import { useEffect, useRef } from 'react';

import { CopyButton } from '@/components/common/CopyButton';
import { Time } from '@/components/common/Time';
import { Button } from '@/components/ui/button';
import { formatBytes } from '@/lib/format';
import { show as issueShow } from '@/routes/projects/issues';
import type { EventSummary, IssueDetail } from '@/types/issues';

type EventNavProps = {
    projectId: number;
    issueId: number;
    event: EventSummary;
    navigation: IssueDetail['navigation'];
};

type Step = { label: string; icon: LucideIcon; target: string | null };

// 44 px on a touch screen (QA-mobile-2).
const STEP_CLASS =
    'pointer-coarse:size-11 aria-disabled:cursor-not-allowed aria-disabled:opacity-50 aria-disabled:hover:bg-card';

/**
 * The event on the page, with its id, time, environment, release and size,
 * and the links to the oldest, older, newer and latest event. A step with
 * no event is a button with `aria-disabled`, so it keeps the focus.
 */
export function EventNav({
    projectId,
    issueId,
    event,
    navigation,
}: EventNavProps) {
    const nav = useRef<HTMLElement>(null);
    const lastStep = useRef<string | null>(null);

    const steps: Step[] = [
        {
            label: 'Oldest event',
            icon: ChevronsLeft,
            target: navigation?.older ? navigation.oldest : null,
        },
        {
            label: 'Older event',
            icon: ChevronLeft,
            target: navigation?.older ?? null,
        },
        {
            label: 'Newer event',
            icon: ChevronRight,
            target: navigation?.newer ?? null,
        },
        {
            label: 'Latest event',
            icon: ChevronsRight,
            target: navigation?.newer ? navigation.latest : null,
        },
    ];

    // At the first or the last event, the used link becomes a button, and
    // React replaces the element. Give the focus back to the same step.
    useEffect(() => {
        const label = lastStep.current;
        lastStep.current = null;

        if (label && document.activeElement === document.body) {
            nav.current
                ?.querySelector<HTMLElement>(`[aria-label="${label}"]`)
                ?.focus();
        }
    }, [event.event_id]);

    return (
        <nav
            ref={nav}
            aria-label="Events of the issue"
            className="flex flex-col gap-3 rounded-xl bg-card px-4 py-3 shadow-sm ring-1 ring-edge sm:flex-row sm:items-center sm:justify-between"
        >
            <div className="flex min-w-0 flex-col gap-1">
                <div className="flex min-w-0 items-center gap-1">
                    <span className="text-muted-foreground sm:text-sm">
                        Event
                    </span>
                    <code className="min-w-0 font-mono text-[0.8125rem] break-all text-foreground">
                        {event.event_id}
                    </code>
                    <CopyButton
                        value={event.event_id}
                        label="Copy the event id"
                    />
                </div>
                <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted-foreground">
                    <Time value={event.received_at} format="local" />
                    {event.environment && (
                        <span className="break-all">{event.environment}</span>
                    )}
                    {event.release && (
                        <span className="font-mono break-all">
                            {event.release}
                        </span>
                    )}
                    <span className="font-mono">
                        {formatBytes(event.payload_size)}
                    </span>
                </p>
            </div>
            <div className="flex shrink-0 gap-1">
                {steps.map(({ label, icon: Icon, target }) =>
                    target ? (
                        <Button
                            key={label}
                            asChild
                            variant="outline"
                            size="icon-sm"
                            className={STEP_CLASS}
                        >
                            <Link
                                href={issueShow(
                                    { project: projectId, issue: issueId },
                                    { query: { event: target } },
                                )}
                                preserveScroll
                                preserveState
                                aria-label={label}
                                title={label}
                                onClick={() => (lastStep.current = label)}
                            >
                                <Icon aria-hidden />
                            </Link>
                        </Button>
                    ) : (
                        <Button
                            key={label}
                            variant="outline"
                            size="icon-sm"
                            className={STEP_CLASS}
                            aria-label={label}
                            aria-disabled="true"
                            title={label}
                        >
                            <Icon aria-hidden />
                        </Button>
                    ),
                )}
            </div>
        </nav>
    );
}
