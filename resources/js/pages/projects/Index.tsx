import { Deferred, Head, Link, router } from '@inertiajs/react';
import { Plus } from 'lucide-react';

import { EmptyState } from '@/components/common/EmptyState';
import { ErrorState } from '@/components/common/ErrorState';
import { Time } from '@/components/common/Time';
import { Sparkline } from '@/components/issues/Sparkline';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import AppLayout from '@/layouts/AppLayout';
import { formatCount } from '@/lib/format';
import { create as projectsCreate } from '@/routes/projects';
import { index as issuesIndex } from '@/routes/projects/issues';

type Project = {
    id: number;
    name: string;
    slug: string;
    platform: string | null;
    /** True when the project sent Sentry or Rollbar payloads in 7 days. */
    legacy_sdk: boolean;
};

/** The deferred counts of one project. */
type ProjectStats = {
    id: number;
    unresolved_count: number;
    events_24h: number;
    /** The event counts of the last 24 hours, oldest hour first. */
    sparkline: number[];
    last_seen: string | null;
};

type IndexProps = {
    projects: Project[];
    /** Absent until the deferred request ends, and after a failure. */
    stats?: ProjectStats[];
    can: { create: boolean };
};

/**
 * "loading" shows skeletons. "unavailable" shows the card with no counts:
 * the counts failed (the page shows the error once, above the list), or
 * the project was created after the first request.
 */
type StatsState = ProjectStats | 'loading' | 'unavailable';

function ProjectItem({
    project,
    stats,
}: {
    project: Project;
    stats: StatsState;
}) {
    const loading = stats === 'loading';
    const counts = typeof stats === 'object' ? stats : null;

    return (
        // The name link covers the whole card, and the card shows the focus
        // ring of the link. The time stays above the link, so its tooltip
        // opens on hover.
        <li className="relative flex flex-col gap-4 rounded-xl bg-card p-5 text-card-foreground shadow-sm ring-1 ring-edge transition-shadow hover:shadow-md has-[a:focus-visible]:outline-2 has-[a:focus-visible]:outline-offset-2 has-[a:focus-visible]:outline-ring">
            <div className="flex items-start justify-between gap-3">
                <div className="flex min-w-0 flex-col gap-1">
                    <h2 className="text-base font-semibold break-words">
                        <Link
                            href={issuesIndex(project.id)}
                            className="outline-none after:absolute after:inset-0 after:rounded-xl"
                        >
                            {project.name}
                        </Link>
                    </h2>
                    <p className="font-mono text-xs text-muted-foreground">
                        {project.platform ?? 'No platform'}
                    </p>
                    {project.legacy_sdk && (
                        <Badge variant="outline" className="w-fit">
                            Legacy SDK
                        </Badge>
                    )}
                </div>
                {loading && <Skeleton aria-hidden className="h-5 w-24" />}
                {counts && (
                    <Badge
                        variant={
                            counts.unresolved_count > 0
                                ? 'destructive'
                                : 'secondary'
                        }
                        className="font-mono tabular-nums"
                    >
                        {formatCount(counts.unresolved_count)} unresolved
                    </Badge>
                )}
            </div>

            {loading && (
                <div aria-hidden className="flex flex-col gap-4">
                    <Skeleton className="h-9 w-full" />
                    <Skeleton className="h-5 w-48" />
                </div>
            )}
            {counts && (
                <>
                    <Sparkline
                        values={counts.sparkline}
                        width={260}
                        height={36}
                        className="w-full"
                    />

                    <dl className="mt-auto flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-sm text-muted-foreground">
                        <div>
                            <dt className="sr-only">Events in 24 hours</dt>
                            <dd className="font-mono tabular-nums">
                                {formatCount(counts.events_24h)}{' '}
                                {counts.events_24h === 1 ? 'event' : 'events'}{' '}
                                in 24 hours
                            </dd>
                        </div>
                        <div className="relative z-10 flex items-center gap-1.5">
                            <dt>Last event</dt>
                            <dd>
                                <Time
                                    value={counts.last_seen}
                                    fallback="No events"
                                    className="text-foreground"
                                />
                            </dd>
                        </div>
                    </dl>
                </>
            )}
        </li>
    );
}

function ProjectList({
    projects,
    stats,
}: {
    projects: Project[];
    /** The counts by project id, or one state for every card. */
    stats: Map<number, ProjectStats> | 'loading' | 'unavailable';
}) {
    return (
        <ul className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
            {projects.map((project) => (
                <ProjectItem
                    key={project.id}
                    project={project}
                    stats={
                        typeof stats === 'string'
                            ? stats
                            : (stats.get(project.id) ?? 'unavailable')
                    }
                />
            ))}
        </ul>
    );
}

function ProjectsWithStats({
    projects,
    stats,
}: {
    projects: Project[];
    stats: ProjectStats[] | undefined;
}) {
    return (
        <Deferred
            data="stats"
            fallback={
                <div className="flex flex-col gap-4">
                    <span role="status" className="sr-only">
                        Loading the project counts
                    </span>
                    <ProjectList projects={projects} stats="loading" />
                </div>
            }
            rescue={({ reloading }) => (
                <div className="flex flex-col gap-4">
                    <ErrorState
                        title="The project counts did not load."
                        description="The projects are below with no counts. Try again to load the counts."
                        onRetry={() => router.reload({ only: ['stats'] })}
                        retrying={reloading}
                    />
                    <ProjectList projects={projects} stats="unavailable" />
                </div>
            )}
        >
            {() => (
                <ProjectList
                    projects={projects}
                    stats={new Map(stats?.map((row) => [row.id, row]))}
                />
            )}
        </Deferred>
    );
}

export default function Index({ projects, stats, can }: IndexProps) {
    const empty = projects.length === 0;

    return (
        <AppLayout>
            <Head title="Projects" />

            <div className="flex flex-col gap-8">
                <div className="flex flex-wrap items-start justify-between gap-4">
                    <div className="flex flex-col gap-1">
                        <h1 className="text-xl font-semibold">Projects</h1>
                        <p className="text-muted-foreground sm:text-sm">
                            Each project has its own DSN, Rollbar tokens, issues
                            and alert rules.
                        </p>
                    </div>
                    {/* With no project, the empty state has the one primary action. */}
                    {can.create && !empty && (
                        <Button asChild>
                            <Link href={projectsCreate()}>
                                <Plus aria-hidden />
                                New project
                            </Link>
                        </Button>
                    )}
                </div>

                {empty ? (
                    can.create ? (
                        <EmptyState
                            title="No projects yet."
                            description="Create a project to get a DSN and a Rollbar token."
                            action={
                                <Button asChild>
                                    <Link href={projectsCreate()}>
                                        <Plus aria-hidden />
                                        Create a project
                                    </Link>
                                </Button>
                            }
                        />
                    ) : (
                        <EmptyState
                            variant="permission"
                            title="No projects yet."
                            description="Ask an admin of the organization to create a project."
                        />
                    )
                ) : (
                    <ProjectsWithStats projects={projects} stats={stats} />
                )}
            </div>
        </AppLayout>
    );
}
