import { Head, Link, router } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { EmptyState } from '@/components/common/EmptyState';
import { ErrorState } from '@/components/common/ErrorState';
import { Pagination } from '@/components/common/Pagination';
import { Time } from '@/components/common/Time';
import {
    SourceMapHeading,
    SourceMapTable,
    type SourceMaps,
} from '@/components/releases/SourceMapTable';
import { Button } from '@/components/ui/button';
import {
    Table,
    TableBody,
    TableCaption,
    TableCell,
    TableHead,
    TableHeader,
    TableRow,
} from '@/components/ui/table';
import { useListFailure } from '@/hooks/use-request-failure';
import AppLayout from '@/layouts/AppLayout';
import { formatCount, formatNumber } from '@/lib/format';
import { rowLink } from '@/lib/row-link';
import { cn } from '@/lib/utils';
import { show as projectShow } from '@/routes/projects';
import {
    show as releaseShow,
    index as releasesIndex,
} from '@/routes/projects/releases';
import type { ListVisit, Page } from '@/types/common';
import type { ProjectRef } from '@/types/projects';

/** One release with the numbers of its stored events. */
type ReleaseRow = {
    id: number;
    version: string;
    created_at: string | null;
    first_event: string | null;
    last_event: string | null;
    events: number;
    new_issues: number;
    /** The newest deploy of the release, or null. */
    last_deploy: { environment: string; deployed_at: string } | null;
};

type IndexProps = {
    project: ProjectRef;
    releases: Page<ReleaseRow>;
    /** The newest maps that a build uploaded with no release. */
    sourceMaps: SourceMaps;
};

// Below 640 px the first event, the events and the last deploy columns do not show.
const WIDE = 'hidden sm:table-cell';

/** A click on the row opens the release of its link. */
const ROW_LINK = rowLink('a');

export default function Index({ project, releases, sourceMaps }: IndexProps) {
    const releasesPath = releasesIndex(project.id).url;
    const heading = useRef<HTMLHeadingElement>(null);
    const [loading, setLoading] = useState(false);
    const { failure, clear, handlersFor } = useListFailure();

    /** Only the rows reload, and a new page starts at the top. */
    function pageVisit(href: string): ListVisit {
        return {
            only: ['releases'],
            preserveState: true,
            onStart: () => setLoading(true),
            onFinish: () => setLoading(false),
            onSuccess: clear,
            ...handlersFor(href),
        };
    }

    /**
     * A visit from a control that the new page removes, for example Try
     * again. The focus then goes to the h1, not to the body.
     */
    function pageVisitWithFocus(href: string): ListVisit {
        return {
            ...pageVisit(href),
            onSuccess: () => {
                clear();
                heading.current?.focus();
            },
        };
    }

    let list;

    if (failure) {
        list = (
            <ErrorState
                title="The releases did not load."
                description={failure.message}
                retrying={loading}
                onRetry={() =>
                    router.get(
                        failure.href,
                        {},
                        pageVisitWithFocus(failure.href),
                    )
                }
            />
        );
    } else if (releases.data.length > 0) {
        list = (
            <>
                <ReleaseTable
                    projectId={project.id}
                    releases={releases.data}
                    busy={loading}
                />
                <Pagination
                    meta={releases.meta}
                    visit={pageVisit}
                    focusTarget={heading}
                />
            </>
        );
    } else if (releases.meta.prev_cursor !== null) {
        // A page number past the end, for example from an old link.
        list = (
            <EmptyState
                title="This page has no releases."
                action={
                    <Button variant="outline" asChild>
                        <Link
                            href={releasesPath}
                            {...pageVisitWithFocus(releasesPath)}
                        >
                            Go to the first page
                        </Link>
                    </Button>
                }
            />
        );
    } else {
        list = (
            <EmptyState
                title="No releases yet."
                description="Set the release option of the SDK, for example the git commit or the version of your app. Each new version shows here."
            />
        );
    }

    return (
        <AppLayout
            breadcrumbs={[
                { title: project.name, href: projectShow(project.id) },
                { title: 'Releases', href: releasesPath },
            ]}
        >
            <Head title={`Releases - ${project.name}`} />

            <div className="flex flex-col gap-6">
                <header className="flex flex-col gap-1">
                    <h1
                        ref={heading}
                        tabIndex={-1}
                        className="text-xl font-semibold text-foreground"
                    >
                        Releases
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        Mothtrap adds a release when an event or a deploy names
                        a new version.
                    </p>
                </header>

                {list}

                {sourceMaps.total > 0 && (
                    <MapsWithNoRelease sourceMaps={sourceMaps} />
                )}
            </div>
        </AppLayout>
    );
}

/** The maps that an event finds by the debug ID of its file. */
function MapsWithNoRelease({ sourceMaps }: { sourceMaps: SourceMaps }) {
    return (
        <section
            aria-labelledby="source-maps-heading"
            className="mt-2 flex flex-col gap-3"
        >
            <SourceMapHeading id="source-maps-heading" sourceMaps={sourceMaps}>
                Source maps with no release
            </SourceMapHeading>
            <p className="text-muted-foreground sm:text-sm">
                An event finds its map by the debug ID of the file, so these
                maps need no release.
            </p>
            <SourceMapTable
                maps={sourceMaps.data}
                caption="Source maps with no release, newest first"
            />
            {sourceMaps.total > sourceMaps.data.length && (
                <p className="text-sm text-muted-foreground">
                    The page shows the newest{' '}
                    {formatNumber(sourceMaps.data.length)} files. The REST API
                    lists all {formatNumber(sourceMaps.total)}.
                </p>
            )}
        </section>
    );
}

function ReleaseTable({
    projectId,
    releases,
    busy,
}: {
    projectId: number;
    releases: ReleaseRow[];
    /** True while a new page loads. The old rows stay. */
    busy: boolean;
}) {
    return (
        <Table aria-busy={busy} className="table-fixed">
            <TableCaption className="sr-only">
                Releases, newest first
            </TableCaption>
            <TableHeader>
                <TableRow>
                    <TableHead>Version</TableHead>
                    <TableHead className={cn(WIDE, 'w-32')}>
                        First event
                    </TableHead>
                    <TableHead className="w-28 sm:w-32">Last event</TableHead>
                    <TableHead className={cn(WIDE, 'w-24 text-right')}>
                        Events
                    </TableHead>
                    <TableHead className="w-24 text-right">
                        New issues
                    </TableHead>
                    <TableHead className={cn(WIDE, 'w-40')}>
                        Last deploy
                    </TableHead>
                </TableRow>
            </TableHeader>
            <TableBody>
                {releases.map((release) => (
                    <TableRow
                        key={release.id}
                        className="cursor-pointer has-[a:focus-visible]:bg-muted/60"
                        {...ROW_LINK}
                    >
                        <TableCell className="py-0 whitespace-normal">
                            {/* QA-mobile-2: the link is a 44 px target. */}
                            <Link
                                href={releaseShow({
                                    project: projectId,
                                    release: release.id,
                                })}
                                className="flex min-h-11 items-center rounded-sm font-mono font-medium break-all text-foreground underline-offset-2 focus-ring-inset outline-none hover:underline"
                            >
                                {release.version}
                            </Link>
                        </TableCell>
                        <TableCell className={WIDE}>
                            <Time
                                value={release.first_event}
                                fallback="No events"
                                className="text-xs"
                            />
                        </TableCell>
                        <TableCell>
                            <Time
                                value={release.last_event}
                                fallback="No events"
                                className="text-xs"
                            />
                        </TableCell>
                        <TableCell
                            className={cn(
                                WIDE,
                                'text-right font-mono tabular-nums',
                            )}
                        >
                            {formatCount(release.events)}
                        </TableCell>
                        <TableCell
                            className={cn(
                                'text-right font-mono tabular-nums',
                                release.new_issues > 0
                                    ? 'text-destructive'
                                    : 'text-muted-foreground',
                            )}
                        >
                            {formatCount(release.new_issues)}
                        </TableCell>
                        <TableCell className={cn(WIDE, 'text-xs')}>
                            {release.last_deploy ? (
                                <span className="flex flex-col">
                                    <span className="break-all text-foreground">
                                        {release.last_deploy.environment}
                                    </span>
                                    <Time
                                        value={release.last_deploy.deployed_at}
                                    />
                                </span>
                            ) : (
                                <span className="text-muted-foreground">
                                    No deploys
                                </span>
                            )}
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}
