import { Head, Link } from '@inertiajs/react';
import { useRef } from 'react';

import { EmptyState } from '@/components/common/EmptyState';
import { Pagination } from '@/components/common/Pagination';
import { Time } from '@/components/common/Time';
import { safeUrl } from '@/components/issues/detail/SafeLink';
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
import { formatBytes } from '@/lib/format';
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

/** One uploaded source map of the release. The content never leaves the server. */
type SourceMapRow = {
    id: number;
    name: string;
    source_file: string;
    debug_id: string | null;
    size: number;
    created_at: string | null;
    updated_at: string | null;
    last_used_at: string | null;
};

/** At most 200 maps by name, with the count and the total size of all the maps. */
type SourceMaps = {
    data: SourceMapRow[];
    total: number;
    total_size: number;
};

type ShowProps = {
    project: ProjectRef;
    release: Release;
    deploys: Page<DeployRow>;
    sourceMaps: SourceMaps;
};

// Below 640 px the deploy tool column and the debug ID column do not show.
const WIDE = 'hidden sm:table-cell';

export default function Show({
    project,
    release,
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

            <div className="flex flex-col gap-6">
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
                        <EmptyState
                            title="No deploys yet."
                            description="Send a deploy item from your deploy script with the server key. In a Laravel app, the command mothtrap:deploy of the SDK sends it. Each deploy shows here with its environment and commit."
                        />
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
            <div className="flex flex-wrap items-baseline justify-between gap-2">
                <h2
                    id="source-maps-heading"
                    className="text-base font-semibold text-foreground"
                >
                    Source maps
                </h2>
                {sourceMaps.total > 0 && (
                    <p className="text-sm text-muted-foreground">
                        {sourceMaps.total}{' '}
                        {sourceMaps.total === 1 ? 'file' : 'files'},{' '}
                        {formatBytes(sourceMaps.total_size)}
                    </p>
                )}
            </div>
            {sourceMaps.total > 0 ? (
                <>
                    <SourceMapTable maps={sourceMaps.data} />
                    {hidden > 0 && (
                        <p className="text-sm text-muted-foreground">
                            The page shows the first {sourceMaps.data.length}{' '}
                            files by name. The REST API lists all{' '}
                            {sourceMaps.total}.
                        </p>
                    )}
                </>
            ) : (
                <EmptyState
                    title="No source maps yet."
                    description="Upload the source maps of this release from your CI job, with an API token that has the releases:write ability. Then the stack traces of minified JavaScript show the original files and lines."
                />
            )}
        </section>
    );
}

function SourceMapTable({ maps }: { maps: SourceMapRow[] }) {
    return (
        <Table className="table-fixed">
            <TableCaption className="sr-only">
                Source maps of the release, by name
            </TableCaption>
            <TableHeader>
                <TableRow>
                    <TableHead>Name</TableHead>
                    <TableHead className="w-20 sm:w-24">Size</TableHead>
                    <TableHead className={cn(WIDE, 'w-1/4')}>
                        Debug ID
                    </TableHead>
                    <TableHead className="w-28 sm:w-36">Uploaded</TableHead>
                </TableRow>
            </TableHeader>
            <TableBody>
                {maps.map((map) => (
                    <TableRow key={map.id}>
                        <TableCell className="font-mono text-xs break-all whitespace-normal text-foreground">
                            {map.name}
                        </TableCell>
                        <TableCell className="text-xs">
                            {formatBytes(map.size)}
                        </TableCell>
                        <TableCell
                            className={cn(
                                WIDE,
                                'font-mono text-xs break-all whitespace-normal',
                            )}
                        >
                            {map.debug_id ?? (
                                <span className="font-sans text-muted-foreground">
                                    None
                                </span>
                            )}
                        </TableCell>
                        <TableCell>
                            <Time
                                value={map.updated_at ?? map.created_at}
                                className="text-xs"
                            />
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}
