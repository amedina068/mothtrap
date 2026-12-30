import { Head, Link } from '@inertiajs/react';
import { useRef } from 'react';

import { Pagination } from '@/components/common/Pagination';
import { Time } from '@/components/common/Time';
import { safeUrl } from '@/components/issues/detail/SafeLink';
import { ReleaseFacts, type Facts } from '@/components/releases/ReleaseFacts';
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
import AppLayout from '@/layouts/AppLayout';
import { formatNumber } from '@/lib/format';
import { cn } from '@/lib/utils';
import { show as projectShow } from '@/routes/projects';
import { index as issuesIndex } from '@/routes/projects/issues';
import {
    show as releaseShow,
    index as releasesIndex,
} from '@/routes/projects/releases';
import type { ListVisit, Page } from '@/types/common';
import type { ProjectRef } from '@/types/projects';

/** The commit of a release or of a deploy. `url` is set only with a repository link. */
type Commit = {
    sha: string;
    repository: string | null;
    url: string | null;
};

type ReleaseCommit = Commit & {
    /** `deploy` or `release_name`. */
    source: string;
};

type Release = {
    id: number;
    version: string;
    created_at: string | null;
    released_at: string | null;
    commit: ReleaseCommit | null;
};

/** One deploy of the release (protocol 1.2). */
type DeployRow = {
    id: number;
    client_id: string;
    release: string;
    environment: string;
    deployed_at: string;
    started_at: string | null;
    finished_at: string | null;
    commit: Commit | null;
    name: string | null;
    url: string | null;
};

type ShowProps = {
    project: ProjectRef;
    release: Release;
    /** Deferred: the page shows before the numbers load. */
    facts?: Facts;
    deploys: Page<DeployRow>;
    sourceMaps: SourceMaps;
};

// Below 640 px the deploy tool column does not show.
const WIDE = 'hidden sm:table-cell';

export default function Show({
    project,
    release,
    facts,
    deploys,
    sourceMaps,
}: ShowProps) {
    const heading = useRef<HTMLHeadingElement>(null);
    const issuesPath = issuesIndex(project.id, {
        query: { release: release.version, status: 'all' },
    }).url;

    function pageVisit(): ListVisit {
        return { only: ['deploys'], preserveState: true };
    }

    return (
        <AppLayout
            breadcrumbs={[
                { title: project.name, href: projectShow(project.id) },
                { title: 'Releases', href: releasesIndex(project.id) },
                {
                    title: release.version,
                    href: releaseShow({
                        project: project.id,
                        release: release.id,
                    }),
                },
            ]}
        >
            <Head title={`${release.version} - ${project.name}`} />

            <div className="flex flex-col gap-8">
                <header className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
                    <div className="flex min-w-0 flex-col gap-1">
                        <h1
                            ref={heading}
                            tabIndex={-1}
                            className="font-mono text-xl font-semibold break-all text-foreground"
                        >
                            {release.version}
                        </h1>
                        <p className="text-muted-foreground sm:text-sm">
                            First seen{' '}
                            <Time
                                value={release.created_at}
                                fallback="at an unknown time"
                            />
                            {release.released_at && (
                                <>
                                    . First deploy{' '}
                                    <Time value={release.released_at} />
                                </>
                            )}
                            .
                        </p>
                        <ReleaseCommitLine commit={release.commit} />
                    </div>
                    <Button variant="outline" asChild>
                        <Link href={issuesPath}>View the issues</Link>
                    </Button>
                </header>

                <ReleaseFacts projectId={project.id} facts={facts} />

                <section
                    aria-labelledby="deploys-heading"
                    className="flex flex-col gap-3"
                >
                    <h2
                        id="deploys-heading"
                        className="text-base font-semibold text-foreground"
                    >
                        Deploys
                    </h2>
                    {deploys.data.length > 0 ? (
                        <>
                            <DeployTable deploys={deploys.data} />
                            <Pagination
                                meta={deploys.meta}
                                visit={pageVisit}
                                focusTarget={heading}
                            />
                        </>
                    ) : (
                        <p className="text-muted-foreground sm:text-sm">
                            No deploys yet. Send a deploy item from your deploy
                            script. In a Laravel app, run{' '}
                            <code className="font-mono">mothtrap:deploy</code>.
                        </p>
                    )}
                </section>

                <SourceMapSection sourceMaps={sourceMaps} />
            </div>
        </AppLayout>
    );
}

function ReleaseCommitLine({ commit }: { commit: ReleaseCommit | null }) {
    if (commit === null) {
        return (
            <p className="text-sm text-muted-foreground">
                No commit. Send a deploy with a commit, or use the commit SHA as
                the release name.
            </p>
        );
    }

    return (
        <p className="text-sm text-muted-foreground">
            Commit <CommitLink commit={commit} />
            {commit.source === 'deploy'
                ? ' from a deploy'
                : ' from the release name'}
            {commit.repository && ` in ${commit.repository}`}.
        </p>
    );
}

/** The short SHA. It is a link to GitHub when the server sent a URL. */
function CommitLink({ commit }: { commit: Commit }) {
    const short = commit.sha.slice(0, 7);
    const url = safeUrl(commit.url);

    if (url === null) {
        return <span className="font-mono">{short}</span>;
    }

    return (
        <a
            href={url}
            target="_blank"
            rel="noopener noreferrer"
            className="rounded-sm font-mono text-foreground underline underline-offset-2 focus-ring"
        >
            {short}
            <span className="sr-only"> (opens GitHub)</span>
        </a>
    );
}

function DeployTable({ deploys }: { deploys: DeployRow[] }) {
    return (
        <Table className="table-fixed">
            <TableCaption className="sr-only">
                Deploys, newest first
            </TableCaption>
            <TableHeader>
                <TableRow>
                    <TableHead>Environment</TableHead>
                    <TableHead className="w-28 sm:w-36">Time</TableHead>
                    <TableHead className="w-24">Commit</TableHead>
                    <TableHead className={cn(WIDE, 'w-1/3')}>Deploy</TableHead>
                </TableRow>
            </TableHeader>
            <TableBody>
                {deploys.map((deploy) => (
                    <TableRow key={deploy.id}>
                        <TableCell className="font-medium break-all whitespace-normal text-foreground">
                            {deploy.environment}
                        </TableCell>
                        <TableCell>
                            <Time
                                value={deploy.deployed_at}
                                className="text-xs"
                            />
                        </TableCell>
                        <TableCell>
                            {deploy.commit ? (
                                <CommitLink commit={deploy.commit} />
                            ) : (
                                <span className="text-muted-foreground">
                                    None
                                </span>
                            )}
                        </TableCell>
                        <TableCell
                            className={cn(WIDE, 'break-all whitespace-normal')}
                        >
                            <DeployTool deploy={deploy} />
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

/** The name of the deploy, a link when the deploy has an `http` or `https` URL. */
function DeployTool({ deploy }: { deploy: DeployRow }) {
    const url = safeUrl(deploy.url);
    const label = deploy.name ?? (url ? 'Open the deploy' : null);

    if (label === null) {
        return <span className="text-muted-foreground">No name</span>;
    }

    if (url === null) {
        return <span className="text-sm">{label}</span>;
    }

    return (
        <a
            href={url}
            target="_blank"
            rel="noopener noreferrer"
            className="rounded-sm text-sm text-foreground underline underline-offset-2 focus-ring"
        >
            {label}
        </a>
    );
}

function SourceMapSection({ sourceMaps }: { sourceMaps: SourceMaps }) {
    const hidden = sourceMaps.total - sourceMaps.data.length;

    return (
        <section
            aria-labelledby="source-maps-heading"
            className="flex flex-col gap-3"
        >
            <SourceMapHeading id="source-maps-heading" sourceMaps={sourceMaps}>
                Source maps
            </SourceMapHeading>
            {sourceMaps.total > 0 ? (
                <>
                    <SourceMapTable
                        maps={sourceMaps.data}
                        caption="Source maps of the release, by name"
                    />
                    {hidden > 0 && (
                        <p className="text-sm text-muted-foreground">
                            The page shows the first{' '}
                            {formatNumber(sourceMaps.data.length)} files by
                            name. The REST API lists all{' '}
                            {formatNumber(sourceMaps.total)}.
                        </p>
                    )}
                </>
            ) : (
                <p className="text-muted-foreground sm:text-sm">
                    No source maps yet. Upload them from your CI job. The maps
                    of the Vite plugin have no release and show on the Releases
                    page.
                </p>
            )}
        </section>
    );
}
