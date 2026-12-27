import { Head } from '@inertiajs/react';

import { EmptyState } from '@/components/common/EmptyState';
import { ActivityFeed } from '@/components/issues/detail/ActivityFeed';
import { BreadcrumbTimeline } from '@/components/issues/detail/BreadcrumbTimeline';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import type { IssueChart } from '@/components/issues/detail/EventChart';
import { EventChart } from '@/components/issues/detail/EventChart';
import { EventContext } from '@/components/issues/detail/EventContext';
import { EventFacts } from '@/components/issues/detail/EventFacts';
import { EventNav } from '@/components/issues/detail/EventNav';
import { FixedBy } from '@/components/issues/detail/FixedBy';
import { IssueActions } from '@/components/issues/detail/IssueActions';
import {
    IssueFacts,
    IssueNumbers,
} from '@/components/issues/detail/IssueFacts';
import { IssueHeader } from '@/components/issues/detail/IssueHeader';
import { IssueShortcuts } from '@/components/issues/detail/IssueShortcuts';
import {
    DeferredTicketMenu,
    TicketLinks,
} from '@/components/issues/detail/IssueTickets';
import { OmittedValuesNotice } from '@/components/issues/detail/OmittedValuesNotice';
import { EventMessage, RawEvent } from '@/components/issues/detail/RawEvent';
import {
    RequestPanel,
    TaskPanel,
} from '@/components/issues/detail/RequestPanel';
import { StackTrace } from '@/components/issues/detail/StackTrace';
import { SuspectCommitsSection } from '@/components/issues/detail/SuspectCommits';
import { TagSummary } from '@/components/issues/TagSummary';
import { useDeferredProp } from '@/hooks/use-deferred-prop';
import { useLivePoll } from '@/hooks/use-live-poll';
import AppLayout from '@/layouts/AppLayout';
import { eventContext } from '@/lib/event-context';
import { issueMessage } from '@/lib/issue-title';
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
    const context = eventContext(detail);
    // With no stored event, only the title can tell.
    const exception = event === null || detail.exceptions.length > 0;
    const title = issueMessage(issue.title, exception);
    const lastChart = useDeferredProp('chart', chart);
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
                {
                    title: issue.short_id,
                    href: issueShow([project.id, issue.id]),
                },
            ]}
            headerActions={
                <IssueShortcuts issue={issue} canUpdate={can.update} />
            }
        >
            <Head title={title} />

            <div className="flex flex-col gap-4 sm:gap-5">
                <IssueHeader
                    issue={issue}
                    exception={exception}
                    link={link}
                    tickets={
                        <TicketLinks
                            projectId={project.id}
                            issueId={issue.id}
                            tickets={tickets}
                            canUpdate={can.update}
                        />
                    }
                    actions={
                        <IssueActions
                            issue={issue}
                            members={members}
                            canUpdate={can.update}
                            canDelete={can.manage}
                            ticketMenu={
                                <DeferredTicketMenu
                                    projectId={project.id}
                                    issueId={issue.id}
                                    providers={ticketProviders}
                                />
                            }
                        />
                    }
                />

                <div className="relative flex flex-col gap-2 empty:hidden">
                    {event && (
                        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
                            <EventFacts detail={detail} context={context} />
                            <EventNav
                                projectId={project.id}
                                issueId={issue.id}
                                event={event}
                                navigation={detail.navigation}
                            />
                        </div>
                    )}
                    <IssueNumbers issue={issue} counts={counts ?? issue} />
                </div>

                {/* The DOM order is the order on a phone and of the Tab key:
                the event, then the numbers and the comments of the issue. */}
                <div className="grid grid-cols-1 gap-10 xl:grid-cols-[minmax(0,1fr)_18rem]">
                    <div className="flex min-w-0 flex-col gap-10">
                        {event ? (
                            <div className="flex min-w-0 flex-col gap-8 empty:hidden">
                                <OmittedValuesNotice event={event} />
                                <EventMessage event={event} heading={title} />
                                {/* A message event with no trace shows no empty trace. */}
                                {(detail.exceptions.length > 0 ||
                                    !event.message) && (
                                    // A new event starts with its own frames open.
                                    <StackTrace
                                        key={event.event_id}
                                        exceptions={detail.exceptions}
                                        heading={title}
                                        release={event.release}
                                        projectId={project.id}
                                    />
                                )}
                            </div>
                        ) : (
                            <EmptyState
                                title="No stored event."
                                description="The retention job deleted the old events of this issue. The counts and the chart stay."
                            />
                        )}
                        <SuspectCommitsSection
                            suspects={suspectCommits}
                            projectId={project.id}
                            issueId={issue.id}
                        />
                        <FixedBy commits={fixedBy} />
                        {event && (
                            <>
                                <BreadcrumbTimeline
                                    key={`crumbs-${event.event_id}`}
                                    breadcrumbs={detail.breadcrumbs}
                                />
                                <RequestPanel
                                    detail={detail}
                                    context={context}
                                />
                                <TaskPanel context={context} />
                                <EventContext
                                    detail={detail}
                                    context={context}
                                />
                                <RawEvent detail={detail} context={context} />
                            </>
                        )}
                    </div>

                    <div className="flex min-w-0 flex-col gap-8">
                        <IssueFacts
                            issue={issue}
                            counts={counts ?? issue}
                            live={live}
                        />
                        <DeferredSection
                            title="Events over time"
                            errorTitle="The event chart did not load."
                            data={
                                lastChart.value && !lastChart.failed
                                    ? undefined
                                    : CHART_PROPS
                            }
                        >
                            {() =>
                                lastChart.value && (
                                    <EventChart chart={lastChart.value} />
                                )
                            }
                        </DeferredSection>
                        <TagSummary
                            tags={detail.tags}
                            omitted={detail.omitted_tags}
                            events={issue.times_seen}
                            issuesPath={issuesIndex(project.id).url}
                        />
                        <ActivityFeed
                            activity={activity}
                            projectId={project.id}
                            issueId={issue.id}
                            canComment={can.update}
                        />
                    </div>
                </div>
            </div>
        </AppLayout>
    );
}
