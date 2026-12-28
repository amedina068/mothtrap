import { Link } from '@inertiajs/react';
import type { LucideIcon } from 'lucide-react';
import {
    ChevronLeft,
    ChevronRight,
    ChevronsLeft,
    ChevronsRight,
} from 'lucide-react';
import { useEffect, useRef } from 'react';

import { Time } from '@/components/common/Time';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';
import { show as issueShow } from '@/routes/projects/issues';
import type { EventSummary, IssueDetail } from '@/types/issues';

type EventNavProps = {
    projectId: number;
    issueId: number;
    event: EventSummary;
    navigation: IssueDetail['navigation'];
};

type Step = {
    label: string;
    icon: LucideIcon;
    target: string | null;
    /** Not below 640 px, so the time and the steps have one row. */
    wide?: boolean;
};

// 44 px on a touch screen (QA-mobile-2).
const STEP_CLASS =
    'pointer-coarse:size-11 aria-disabled:cursor-not-allowed aria-disabled:opacity-50 aria-disabled:hover:bg-card';

/**
 * The time of the event on the page, and the links to the oldest, older,
 * newer and latest event. Below 640 px only the older and the newer event
 * have a link. The time is when the event occurred, because the events of
 * one batch arrive at the same time. It has the seconds, because the events
 * of a burst have the same age. A screen reader hears the new time after
 * each step. A step with no event is a button with `aria-disabled`, so it
 * keeps the focus.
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
            wide: true,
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
            wide: true,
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
            className="flex shrink-0 items-center gap-x-3 text-sm text-muted-foreground max-sm:w-full max-sm:justify-between"
        >
            <span
                aria-live="polite"
                aria-atomic="true"
                className="inline-flex items-baseline gap-1.5"
            >
                Event{' '}
                {/* The key makes a new element also for two events of one
                second, so a screen reader speaks each time. */}
                <Time
                    key={event.event_id}
                    value={event.occurred_at ?? event.received_at}
                    format="exact"
                    className="text-foreground"
                />
            </span>
            <div className="flex shrink-0 gap-1">
                {steps.map(({ label, icon: Icon, target, wide }) =>
                    target ? (
                        <Button
                            key={label}
                            asChild
                            variant="outline"
                            size="icon-sm"
                            className={cn(STEP_CLASS, wide && 'max-sm:hidden')}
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
                            className={cn(STEP_CLASS, wide && 'max-sm:hidden')}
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
