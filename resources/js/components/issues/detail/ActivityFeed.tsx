import { Link } from '@inertiajs/react';

import { Time } from '@/components/common/Time';
import { CommentForm } from '@/components/issues/detail/CommentForm';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { asText, formatNumber, formatTime } from '@/lib/format';
import { cameBackText } from '@/lib/issue-state';
import { shortRelease } from '@/lib/release';
import { show as issueShow } from '@/routes/projects/issues';
import type { ActivityItem, MuteEnded } from '@/types/issues';

/** The name of a ticket of each provider in the activity. */
const TICKET_NAMES: Record<string, string> = {
    github: 'GitHub issue',
    linear: 'Linear issue',
    shortcut: 'Shortcut story',
    jira: 'Jira issue',
};

/** "commit a1b2c3d in acme/shop" from the data of a commit row. */
function commitText(data: Record<string, unknown>): string {
    const sha = asText(data.short_sha) ?? 'a commit';
    const repository = asText(data.repository);

    return repository ? `commit ${sha} in ${repository}` : `commit ${sha}`;
}

/** The release of the row. A commit id shows 7 characters. */
function releaseText(data: Record<string, unknown>): string | null {
    const release = asText(data.release);

    return release && shortRelease(release);
}

/** One activity row in words. The actor goes before it. */
export function describeActivity(item: ActivityItem): string {
    const data = item.data ?? {};

    switch (item.type) {
        case 'resolved':
            return 'resolved the issue';
        case 'resolved_in_release':
            return data.next_release === true
                ? `resolved the issue in the next release after ${releaseText(data) ?? 'the latest release'}`
                : `resolved the issue in ${releaseText(data) ?? 'a release'}`;
        case 'regressed':
        // The demo data of v0.10.0 and earlier has this name.
        case 'regression':
            return asText(data.release)
                ? `reopened this issue: it came back in ${releaseText(data)}`
                : 'reopened this issue: it came back';
        case 'level_raised':
            return `raised the level from ${asText(data.from) ?? 'a lower level'} to ${asText(data.to) ?? 'a higher level'}`;
        case 'unresolved':
            return 'unresolved the issue';
        case 'muted':
            if (data.condition === 'worse') {
                return 'muted the issue until it gets worse';
            }

            if (data.condition === 'events') {
                const count = Number(data.count);

                return `muted the issue until ${formatNumber(count)} more ${count === 1 ? 'event' : 'events'}`;
            }

            return data.until
                ? `muted the issue until ${formatTime(String(data.until), 'local')}`
                : 'muted the issue';
        case 'unmuted':
            return data.condition
                ? `opened the muted issue again. ${cameBackText(data as MuteEnded)}`
                : 'the mute ended';
        case 'assigned':
            return `assigned the issue to ${asText(data.assignee_name) ?? 'a member'}`;
        case 'unassigned':
            return 'removed the assignee';
        case 'ticket_created':
            return `created the ${TICKET_NAMES[String(data.provider)] ?? 'ticket'} ${asText(data.external_key) ?? ''}`.trimEnd();
        case 'ticket_linked':
            return `linked the ticket ${asText(data.external_key) ?? ''}`.trimEnd();
        case 'ticket_unlinked':
            return `unlinked the ticket ${asText(data.external_key) ?? ''}`.trimEnd();
        case 'resolved_by_commit':
            if (data.next_release === true) {
                return `resolved the issue in the next release after ${releaseText(data) ?? 'the latest release'} with ${commitText(data)}`;
            }

            return asText(data.release)
                ? `resolved the issue in ${releaseText(data)} with ${commitText(data)}`
                : `resolved the issue with ${commitText(data)}`;
        case 'commit_referenced':
            return `referenced the issue in ${commitText(data)}`;
        default:
            return item.type.replaceAll('_', ' ');
    }
}

/**
 * The link to the event that raised the level. There is no link when the
 * retention deleted the event.
 */
function RaisingEventLink({
    item,
    projectId,
    issueId,
}: {
    item: ActivityItem;
    projectId: number;
    issueId: number;
}) {
    const eventId =
        item.type === 'level_raised' ? asText(item.data?.event_id) : null;

    if (eventId === null) {
        return null;
    }

    return (
        <>
            {' '}
            <Link
                href={issueShow(
                    { project: projectId, issue: issueId },
                    { query: { event: eventId } },
                )}
                className="rounded-sm text-foreground underline underline-offset-2 focus-ring"
            >
                View the event
            </Link>
        </>
    );
}

type ActivityFeedProps = {
    activity: ActivityItem[];
    projectId: number;
    issueId: number;
    canComment: boolean;
};

/**
 * The comments and the state changes of the issue, newest first. Comments
 * are plain text. A member who cannot change the issue sees why there is
 * no comment input.
 */
export function ActivityFeed({
    activity,
    projectId,
    issueId,
    canComment,
}: ActivityFeedProps) {
    return (
        <DeferredSection
            title="Activity"
            errorTitle="The activity did not show."
        >
            {() => (
                <div className="flex flex-col gap-4">
                    {canComment ? (
                        <CommentForm projectId={projectId} issueId={issueId} />
                    ) : (
                        <p className="text-muted-foreground sm:text-sm">
                            You can read this issue. Ask an admin of the
                            organization for access to comment.
                        </p>
                    )}
                    {activity.length === 0 ? (
                        <p className="text-muted-foreground sm:text-sm">
                            No activity yet.
                        </p>
                    ) : (
                        <ol className="flex flex-col divide-y divide-border">
                            {activity.map((item) => (
                                <li
                                    key={item.key}
                                    className="flex flex-col gap-1 py-2.5 text-sm"
                                >
                                    <div className="flex flex-wrap items-baseline justify-between gap-x-2">
                                        <span className="min-w-0 text-body">
                                            <span className="font-medium text-foreground">
                                                {item.user ??
                                                    (item.type === 'comment'
                                                        ? 'A removed user'
                                                        : 'Mothtrap')}
                                            </span>{' '}
                                            {item.type === 'comment'
                                                ? 'commented'
                                                : describeActivity(item)}
                                            <RaisingEventLink
                                                item={item}
                                                projectId={projectId}
                                                issueId={issueId}
                                            />
                                        </span>
                                        <Time
                                            value={item.created_at}
                                            className="text-xs text-muted-foreground"
                                        />
                                    </div>
                                    {item.type === 'comment' && (
                                        <p className="break-words whitespace-pre-wrap text-foreground">
                                            {item.body}
                                        </p>
                                    )}
                                </li>
                            ))}
                        </ol>
                    )}
                </div>
            )}
        </DeferredSection>
    );
}
