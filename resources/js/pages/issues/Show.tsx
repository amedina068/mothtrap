import { Head } from '@inertiajs/react';

import { EmptyState } from '@/components/common/EmptyState';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { EventNav } from '@/components/issues/detail/EventNav';
import {
    EventMessage,
    EventPanel,
} from '@/components/issues/detail/EventPanel';
import { IssueActions } from '@/components/issues/detail/IssueActions';
import { IssueFacts } from '@/components/issues/detail/IssueFacts';
import { IssueHeader } from '@/components/issues/detail/IssueHeader';
import { StackTrace } from '@/components/issues/detail/StackTrace';
import { useLivePoll } from '@/hooks/useLivePoll';
import AppLayout from '@/layouts/AppLayout';
import { formatNumber } from '@/lib/format';
import { show as projectShow } from '@/routes/projects';
import {
    show as issueShow,
    index as issuesIndex,
} from '@/routes/projects/issues';
import type { ChartPoint, IssueCounts, IssueDetail } from '@/types/issues';
import type { Member } from '@/types/members';
import type { ProjectRef } from '@/types/projects';

type IssueChart = { hours: ChartPoint[]; days: ChartPoint[] };

type ShowProps = {
    project: ProjectRef;
    detail: IssueDetail;
    /** Absent on a visit. The poll loads it. */
    counts?: IssueCounts;
    /** Deferred: absent until it loads, and after a failure. */
    chart?: IssueChart;
    can: { update: boolean };
    /** The assignee choices. */
    members: Member[];
};

// A module constant, so the poll gets the same array on each render.
const POLL_PROPS = ['counts'];
const CHART_PROPS = ['chart'];

function total(points: ChartPoint[]): number {
    return points.reduce((sum, point) => sum + point.count, 0);
}

function plural(count: number): string {
    return `${formatNumber(count)} ${count === 1 ? 'event' : 'events'}`;
}

function ChartSummary({ chart }: { chart: IssueChart }) {
    return (
        <p className="text-body sm:text-sm">
            {plural(total(chart.hours))} in the last 24 hours.{' '}
            {plural(total(chart.days))} in the last 14 days.
        </p>
    );
}

export default function Show({
    project,
    detail,
    counts,
    chart,
    can,
    members,
}: ShowProps) {
    const { issue, event } = detail;
    const live = useLivePoll({ only: POLL_PROPS });

    const link = new URL(
        issueShow(
            { project: project.id, issue: issue.id },
            event ? { query: { event: event.event_id } } : undefined,
        ).url,
        window.location.origin,
    ).href;

    return (
        <AppLayout
            breadcrumbs={[
                { title: project.name, href: projectShow(project.id) },
                { title: 'Issues', href: issuesIndex(project.id) },
                { title: issue.title, href: issueShow([project.id, issue.id]) },
            ]}
        >
            <Head title={issue.title} />

            <div className="flex flex-col gap-8">
                <div className="flex flex-col gap-6">
                    <IssueHeader
                        issue={issue}
                        link={link}
                        actions={
                            <IssueActions
                                issue={issue}
                                members={members}
                                canUpdate={can.update}
                            />
                        }
                    />
                    <IssueFacts
                        issue={issue}
                        counts={counts ?? issue}
                        live={live}
                    />
                </div>

                <DeferredSection
                    title="Events over time"
                    errorTitle="The event chart did not load."
                    data={CHART_PROPS}
                >
                    {() => chart && <ChartSummary chart={chart} />}
                </DeferredSection>

                {event ? (
                    <>
                        <EventNav
                            projectId={project.id}
                            issueId={issue.id}
                            event={event}
                            navigation={detail.navigation}
                        />
                        <EventMessage event={event} />
                        {/* A message event with no trace shows no empty trace. */}
                        {(detail.exceptions.length > 0 || !event.message) && (
                            // A new event starts with its own frames open.
                            <StackTrace
                                key={event.event_id}
                                exceptions={detail.exceptions}
                            />
                        )}
                        <EventPanel event={event} />
                    </>
                ) : (
                    <EmptyState
                        title="No stored event."
                        description="The retention job deleted the old events of this issue. The counts and the chart stay."
                    />
                )}
            </div>
        </AppLayout>
    );
}
