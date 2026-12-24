import { Head } from '@inertiajs/react';
import { useRef } from 'react';

import { EmptyState } from '@/components/common/EmptyState';
import { Pagination } from '@/components/common/Pagination';
import { Time } from '@/components/common/Time';
import { LevelBadge } from '@/components/issues/LevelBadge';
import { Button } from '@/components/ui/button';
import { useMutation } from '@/hooks/use-mutation';
import AppLayout from '@/layouts/AppLayout';
import { formatNumber } from '@/lib/format';
import { TOUCH } from '@/lib/touch';
import { show as projectShow } from '@/routes/projects';
import {
    destroy,
    index as discardedIndex,
} from '@/routes/projects/discarded-groups';
import { edit as settingsEdit } from '@/routes/projects/settings';
import type { Page } from '@/types/common';
import type { Level } from '@/types/issues';
import type { ProjectRef } from '@/types/projects';

type DiscardedGroup = {
    id: number;
    title: string;
    culprit: string | null;
    level: Level;
    /** The events that the server counted and did not store. */
    events: number;
    last_event_at: string | null;
    discarded_by: { id: number; name: string } | null;
    discarded_at: string;
};

type DiscardedGroupsProps = {
    project: ProjectRef;
    groups: Page<DiscardedGroup>;
    can: { manage: boolean };
};

/** The errors that a person deleted and discarded, with one button to undo. */
export default function DiscardedGroups({
    project,
    groups,
    can,
}: DiscardedGroupsProps) {
    const heading = useRef<HTMLHeadingElement>(null);
    const { run, processing } = useMutation();

    const stop = (group: DiscardedGroup) =>
        run(
            `stop-${group.id}`,
            destroy({ project: project.id, group: group.id }),
            {
                preserveState: true,
                // The row and its button go away.
                onSuccess: () => heading.current?.focus(),
            },
        );

    return (
        <AppLayout
            breadcrumbs={[
                { title: project.name, href: projectShow(project.id) },
                { title: 'Settings', href: settingsEdit(project.id) },
                {
                    title: 'Discarded errors',
                    href: discardedIndex(project.id),
                },
            ]}
        >
            <Head title={`Discarded errors - ${project.name}`} />

            <div className="flex max-w-3xl flex-col gap-8">
                <div className="flex flex-col gap-1">
                    <h1
                        ref={heading}
                        tabIndex={-1}
                        className="text-xl font-semibold outline-none"
                    >
                        Discarded errors
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        Mothtrap counts the events of these errors, but it does
                        not store them and sends no alert.
                    </p>
                    {!can.manage && groups.data.length > 0 && (
                        <p className="text-muted-foreground sm:text-sm">
                            Only an admin or an owner can stop a discard.
                        </p>
                    )}
                </div>

                {groups.data.length === 0 ? (
                    <EmptyState
                        title="No discarded errors."
                        description="To stop the storage of an error that you never want to see, open its issue and choose Delete and discard."
                    />
                ) : (
                    <>
                        <ul className="flex flex-col gap-4">
                            {groups.data.map((group) => (
                                <li
                                    key={group.id}
                                    className="flex min-w-0 flex-col gap-4 rounded-xl bg-card p-5 text-card-foreground shadow-sm ring-1 ring-edge sm:flex-row sm:items-start sm:justify-between"
                                >
                                    <div className="flex min-w-0 flex-col gap-1">
                                        <div className="flex">
                                            <LevelBadge level={group.level} />
                                        </div>
                                        <h2 className="text-base font-semibold break-words">
                                            {group.title}
                                        </h2>
                                        {group.culprit && (
                                            <p className="font-mono text-[0.8125rem] break-words text-muted-foreground">
                                                {group.culprit}
                                            </p>
                                        )}
                                        <p className="text-sm text-body">
                                            <span className="font-medium tabular-nums">
                                                {formatNumber(group.events)}
                                            </span>{' '}
                                            {group.events === 1
                                                ? 'event'
                                                : 'events'}{' '}
                                            discarded. Last one:{' '}
                                            <Time
                                                value={group.last_event_at}
                                                fallback="none"
                                            />
                                            .
                                        </p>
                                        <p className="text-sm text-muted-foreground">
                                            Discarded by{' '}
                                            {group.discarded_by?.name ??
                                                'a removed user'}{' '}
                                            <Time value={group.discarded_at} />.
                                        </p>
                                    </div>
                                    {can.manage && (
                                        <Button
                                            size="sm"
                                            variant="outline"
                                            className={`shrink-0 self-start ${TOUCH}`}
                                            loading={processing(
                                                `stop-${group.id}`,
                                            )}
                                            disabled={processing()}
                                            onClick={() => stop(group)}
                                        >
                                            Stop the discard{' '}
                                            <span className="sr-only">
                                                of {group.title}
                                            </span>
                                        </Button>
                                    )}
                                </li>
                            ))}
                        </ul>
                        <Pagination meta={groups.meta} focusTarget={heading} />
                    </>
                )}
            </div>
        </AppLayout>
    );
}
