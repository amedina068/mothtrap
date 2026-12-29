import { Deferred, router } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { ErrorState } from '@/components/common/ErrorState';
import { Time } from '@/components/common/Time';
import { NewIssues, type NewIssue } from '@/components/releases/NewIssues';
import { Skeleton } from '@/components/ui/skeleton';
import { formatNumber } from '@/lib/format';

export type Facts = {
    /** The stored events. Retention deletes old events. */
    events: number;
    new_issues: number;
    last_event: string | null;
    /** At most 5 new issues, the most events first. */
    first_new_issues: NewIssue[];
};

type ReleaseFactsProps = {
    projectId: number;
    /** A deferred prop: undefined until it loads. */
    facts: Facts | undefined;
};

/** The numbers of the release and its first new issues. */
export function ReleaseFacts({ projectId, facts }: ReleaseFactsProps) {
    return (
        <Deferred
            data="facts"
            fallback={<Loading />}
            rescue={({ reloading }) => (
                <ErrorState
                    title="The errors of this release did not load."
                    description="The rest of the page works. Try again to load this section."
                    onRetry={() => router.reload({ only: ['facts'] })}
                    retrying={reloading}
                />
            )}
        >
            {() =>
                facts && (
                    <>
                        <FactList
                            events={formatNumber(facts.events)}
                            newIssues={formatNumber(facts.new_issues)}
                            lastEvent={
                                <Time
                                    value={facts.last_event}
                                    fallback="No events"
                                />
                            }
                        />
                        <NewIssues
                            projectId={projectId}
                            issues={facts.first_new_issues}
                            total={facts.new_issues}
                        />
                    </>
                )
            }
        </Deferred>
    );
}

function FactList(values: {
    events: ReactNode;
    newIssues: ReactNode;
    lastEvent: ReactNode;
}) {
    return (
        <dl className="grid grid-cols-2 gap-4 rounded-xl bg-muted/60 p-4 sm:grid-cols-3">
            <Fact label="Events">{values.events}</Fact>
            <Fact label="New issues">{values.newIssues}</Fact>
            <Fact label="Last event">{values.lastEvent}</Fact>
        </dl>
    );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div className="flex min-w-0 flex-col gap-1">
            <dt className="text-sm text-muted-foreground">{label}</dt>
            <dd className="font-mono font-semibold text-foreground tabular-nums">
                {children}
            </dd>
        </div>
    );
}

function Loading() {
    return (
        <>
            <span role="status" className="sr-only">
                Loading the errors of this release
            </span>
            <div aria-hidden className="flex flex-col gap-8">
                <FactList
                    events={<Skeleton className="h-6 w-16" />}
                    newIssues={<Skeleton className="h-6 w-12" />}
                    lastEvent={<Skeleton className="h-6 w-20" />}
                />
                <div className="flex flex-col gap-3">
                    <Skeleton className="h-6 w-28" />
                    <Skeleton className="h-14 w-full" />
                    <Skeleton className="h-14 w-full" />
                    <Skeleton className="h-14 w-full" />
                </div>
            </div>
        </>
    );
}
