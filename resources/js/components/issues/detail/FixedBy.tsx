import { GitCommitHorizontal } from 'lucide-react';
import { useId } from 'react';

import { httpsUrl } from '@/components/issues/detail/SuspectCommits';
import { shortRelease } from '@/lib/release';
import type { CommitReference } from '@/types/issues';

/** Where Mothtrap found the commit: a push, a merged pull request or a deploy scan. */
export function sourceText(commit: CommitReference): string | null {
    switch (commit.source) {
        case 'push':
            return 'Push';
        case 'pull_request':
            return commit.pull_request_number === null
                ? 'Pull request'
                : `Pull request #${commit.pull_request_number}`;
        case 'deploy_scan':
            return 'Deploy scan';
        default:
            return null;
    }
}

function CommitRow({ commit }: { commit: CommitReference }) {
    const url = httpsUrl(commit.url);
    const sha = <span className="font-mono text-sm">{commit.short_sha}</span>;
    const facts = [
        sourceText(commit),
        commit.author_login && `@${commit.author_login}`,
        commit.repository,
        commit.release && `Release ${shortRelease(commit.release)}`,
    ].filter(Boolean);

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
            <p className="text-sm break-all text-muted-foreground">
                {facts.join(' · ')}
            </p>
        </li>
    );
}

type FixedByProps = {
    /** The newest commits first. */
    commits: CommitReference[];
};

/**
 * The commits whose message names the issue in a fix reference, for example
 * "Fixes MOTH-42". Each text that comes from GitHub (the message and the
 * login) shows as plain text. With no commit, the card does not show.
 */
export function FixedBy({ commits }: FixedByProps) {
    const headingId = useId();

    if (commits.length === 0) {
        return null;
    }

    return (
        <section
            aria-labelledby={headingId}
            className="flex min-w-0 flex-col gap-4"
        >
            <h2
                id={headingId}
                className="text-base font-semibold text-foreground"
            >
                Fixed by commits
            </h2>
            <ul className="flex flex-col divide-y divide-edge">
                {commits.map((commit) => (
                    <CommitRow key={commit.sha} commit={commit} />
                ))}
            </ul>
        </section>
    );
}
