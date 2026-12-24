import { Head } from '@inertiajs/react';

import { EmptyState } from '@/components/common/EmptyState';
import { ActivityFeed } from '@/components/issues/detail/ActivityFeed';
import { BreadcrumbTimeline } from '@/components/issues/detail/BreadcrumbTimeline';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import type { IssueChart } from '@/components/issues/detail/EventChart';
import { EventChart } from '@/components/issues/detail/EventChart';
import { EventContext } from '@/components/issues/detail/EventContext';
import { EventNav } from '@/components/issues/detail/EventNav';
import {
    EventMessage,
    EventPanel,
} from '@/components/issues/detail/EventPanel';
import { FixedBy } from '@/components/issues/detail/FixedBy';
import { IssueActions } from '@/components/issues/detail/IssueActions';
import { IssueFacts } from '@/components/issues/detail/IssueFacts';
import { IssueHeader } from '@/components/issues/detail/IssueHeader';
import { IssueTickets } from '@/components/issues/detail/IssueTickets';
import { LaravelPanel } from '@/components/issues/detail/LaravelPanel';
import { RequestPanel } from '@/components/issues/detail/RequestPanel';
import { StackTrace } from '@/components/issues/detail/StackTrace';
import { SuspectCommitsSection } from '@/components/issues/detail/SuspectCommits';
import { TagSummary } from '@/components/issues/TagSummary';
import { useLivePoll } from '@/hooks/use-live-poll';
import AppLayout from '@/layouts/AppLayout';
import { show as projectShow } from '@/routes/projects';
import {
    show as issueShow,
    index as issuesIndex,
} from '@/routes/projects/issues';
import type {
    ActivityItem,
    CommitReference,
    IssueCounts,
    IssueDetail,
    IssueTicket,
    SuspectCommits,
    TicketProviders,
} from '@/types/issues';
import type { Member } from '@/types/members';
import type { ProjectRef } from '@/types/projects';

type ShowProps = {
    project: ProjectRef;
    detail: IssueDetail;
    /** Absent on a visit. The poll loads it. */
    counts?: IssueCounts;
    /** Deferred: absent until it loads, and after a failure. */
    chart?: IssueChart;
    /** Deferred: null when the viewer sees no suspect commits card. */
    suspectCommits?: SuspectCommits | null;
    can: { update: boolean; manage: boolean };
    /** The assignee choices. */
    members: Member[];
    /** The comments and the state changes, newest first. */
    activity: ActivityItem[];
    /** The tickets of the issue, oldest first. */
    tickets: IssueTicket[];
    /** Deferred: the "Create ticket" menu and the draft of a ticket. */
    ticketProviders?: TicketProviders;
    /** The commits that name the issue in a fix reference, newest first. */
    fixedBy?: CommitReference[];
};

// A module constant, so the poll gets the same array on each render.
const POLL_PROPS = ['counts'];
const CHART_PROPS = ['chart'];

export default function Show({
    project,
    detail,
    counts,
    chart,
    suspectCommits,
    can,
    members,
    activity,
    tickets,
    ticketProviders,
    fixedBy = [],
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

            <div className="flex flex-col gap-10">
                <div className="flex flex-col gap-6">
                    <IssueHeader
                        issue={issue}
                        link={link}
                        actions={
                            <IssueActions
                                issue={issue}
                                members={members}
                                canUpdate={can.update}
                                canDelete={can.manage}
                            />
                        }
                    />
                    <IssueTickets
                        projectId={project.id}
                        issueId={issue.id}
                        tickets={tickets}
                        providers={ticketProviders}
                        canUpdate={can.update}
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
                    {() => chart && <EventChart chart={chart} />}
                </DeferredSection>

                <SuspectCommitsSection
                    suspects={suspectCommits}
                    projectId={project.id}
                    issueId={issue.id}
                />

                <FixedBy commits={fixedBy} />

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
                        <BreadcrumbTimeline
                            key={`crumbs-${event.event_id}`}
                            breadcrumbs={detail.breadcrumbs}
                        />
                        <RequestPanel request={detail.request} />
                        <LaravelPanel laravel={detail.laravel} />
                        <EventContext detail={detail} />
                        <EventPanel event={event} />
                    </>
                ) : (
                    <EmptyState
                        title="No stored event."
                        description="The retention job deleted the old events of this issue. The counts and the chart stay."
                    />
                )}

                <TagSummary
                    tags={detail.tags}
                    issuesPath={issuesIndex(project.id).url}
                />

                <ActivityFeed
                    activity={activity}
                    projectId={project.id}
                    issueId={issue.id}
                    canComment={can.update}
                />
            </div>
        </AppLayout>
    );
}
