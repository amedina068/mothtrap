import { Deferred, router } from '@inertiajs/react';
import { GitCommitHorizontal, RefreshCw } from 'lucide-react';
import { useEffect, useId, useRef } from 'react';

import { ErrorState } from '@/components/common/ErrorState';
import { Time } from '@/components/common/Time';
import { Button } from '@/components/ui/button';
import { useDeferredProp } from '@/hooks/use-deferred-prop';
import { useMutation } from '@/hooks/use-mutation';
import { shortRelease } from '@/lib/release';
import { refresh as refreshSuspects } from '@/routes/projects/issues/suspects';
import type {
    SuspectCommit,
    SuspectCommits,
    SuspectReason,
} from '@/types/issues';

/** The card polls a queued lookup this often, at most `MAX_POLLS` times. */
const POLL_MS = 10_000;
const MAX_POLLS = 30;
const SUSPECT_PROPS = ['suspectCommits'];

/** The text of a reason, for example "Last changed line 44 of app/Cart.php". */
export function reasonText(reason: SuspectReason): string {
    if (reason.kind === 'blame') {
        return reason.line === null
            ? `Last changed ${reason.path}`
            : `Last changed line ${reason.line} of ${reason.path}`;
    }

    return reason.release === null
        ? `Changed ${reason.path} in this release`
        : `Changed ${reason.path} in release ${shortRelease(reason.release)}`;
}

/** The URL when it is an `https` URL from the server, else null. */
export function httpsUrl(value: string): string | null {
    try {
        const url = new URL(value);

        return url.protocol === 'https:' ? url.href : null;
    } catch {
        return null;
    }
}

function CommitRow({ commit }: { commit: SuspectCommit }) {
    const url = httpsUrl(commit.url);
    const sha = <span className="font-mono text-sm">{commit.short_sha}</span>;

    return (
        <li className="flex min-w-0 flex-col gap-1 py-3 first:pt-0 last:pb-0">
            <div className="flex min-w-0 items-baseline gap-2">
                <GitCommitHorizontal
                    aria-hidden
                    className="size-4 shrink-0 self-center text-muted-foreground"
                />
                {url ? (
                    <a
                        href={url}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="shrink-0 rounded-sm text-foreground underline underline-offset-2 focus-ring"
                    >
                        {sha}
                        <span className="sr-only"> (opens GitHub)</span>
                    </a>
                ) : (
                    sha
                )}
                <span className="min-w-0 truncate text-sm font-medium text-foreground">
                    {commit.message || 'No commit message'}
                </span>
            </div>
            <p className="text-sm text-muted-foreground">
                {commit.author_name || 'Unknown author'}
                {commit.author_login && ` (@${commit.author_login})`}
                {' · '}
                <Time value={commit.committed_at} fallback="No date" />
            </p>
            <ul className="text-sm break-all text-muted-foreground">
                {commit.reasons.map((reason) => (
                    <li key={reason.kind}>{reasonText(reason)}</li>
                ))}
            </ul>
        </li>
    );
}

type CardProps = {
    suspects: SuspectCommits;
    projectId: number;
    issueId: number;
};

/**
 * The suspect commits of a new issue. Each text that comes from GitHub
 * (the message, the author and the login) shows as plain text.
 */
export function SuspectCommitsCard({
    suspects,
    projectId,
    issueId,
}: CardProps) {
    const headingId = useId();
    const { run, processing } = useMutation();
    const polls = useRef(0);
    const queued = suspects.status === 'queued';

    // A queued lookup ends within a minute. The card reloads its prop until
    // the state changes.
    useEffect(() => {
        if (!queued || polls.current >= MAX_POLLS) {
            return;
        }

        const timer = setTimeout(() => {
            polls.current += 1;
            router.reload({ only: SUSPECT_PROPS });
        }, POLL_MS);

        return () => clearTimeout(timer);
    }, [queued, suspects]);

    return (
        <section
            aria-labelledby={headingId}
            className="flex min-w-0 flex-col gap-4"
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h2
                    id={headingId}
                    className="text-base font-semibold text-foreground"
                >
                    Suspect commits
                </h2>
                {suspects.can_refresh && (
                    <Button
                        size="sm"
                        variant="outline"
                        loading={processing('refresh') || queued}
                        onClick={() =>
                            run(
                                'refresh',
                                refreshSuspects({
                                    project: projectId,
                                    issue: issueId,
                                }),
                                { only: SUSPECT_PROPS, preserveState: true },
                            )
                        }
                    >
                        {!processing('refresh') && !queued && (
                            <RefreshCw aria-hidden />
                        )}
                        Find suspect commits
                    </Button>
                )}
            </div>
            {suspects.commits.length > 0 ? (
                <ul className="flex flex-col divide-y divide-edge">
                    {suspects.commits.map((commit) => (
                        <CommitRow key={commit.sha} commit={commit} />
                    ))}
                </ul>
            ) : (
                <p
                    className="text-sm text-muted-foreground"
                    role={queued ? 'status' : undefined}
                >
                    {suspects.message ?? 'Mothtrap found no suspect commit.'}
                </p>
            )}
        </section>
    );
}

type SectionProps = {
    suspects: SuspectCommits | null | undefined;
    projectId: number;
    issueId: number;
};

/**
 * The card of the deferred prop `suspectCommits`. It shows nothing while
 * the prop loads and nothing when the server sends null (no repository
 * link, or a member with no GitHub installation). While the page loads
 * again, the card stays.
 */
export function SuspectCommitsSection({
    suspects,
    projectId,
    issueId,
}: SectionProps) {
    const { value, failed } = useDeferredProp(SUSPECT_PROPS[0], suspects);

    if (value !== undefined && !failed) {
        return value ? (
            <SuspectCommitsCard
                suspects={value}
                projectId={projectId}
                issueId={issueId}
            />
        ) : null;
    }

    return (
        <Deferred
            data={SUSPECT_PROPS}
            // `<Deferred>` refuses a null fallback. The card shows nothing while it loads.
            fallback={<></>}
            rescue={({ reloading }) => (
                <ErrorState
                    title="The suspect commits did not load."
                    description="The rest of the page works. Try again to load this section."
                    onRetry={() => router.reload({ only: SUSPECT_PROPS })}
                    retrying={reloading}
                />
            )}
        >
            {() => null}
        </Deferred>
    );
}
