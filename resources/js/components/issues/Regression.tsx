import { Time } from '@/components/common/Time';
import { ReleaseName } from '@/components/issues/ReleaseName';
import { StatusBadge } from '@/components/issues/StatusBadge';
import { shortRelease } from '@/lib/release';
import { cn } from '@/lib/utils';
import type { IssueRow, IssueStatus } from '@/types/issues';

/** True while the error is back. A resolve ends the regression. */
export function isRegression(issue: {
    status: IssueStatus;
    is_regression: boolean;
}): boolean {
    return issue.status === 'unresolved' && issue.is_regression;
}

type RegressionProps = {
    issue: Pick<IssueRow, 'regressed_at' | 'regressed_in_release'>;
    /** For a row of a list: small text, and no button and no tab stop. */
    compact?: boolean;
};

/**
 * The "Regression" badge, then in which release and when the error came
 * back. The release is the one of the event that opened the issue again,
 * and not the one of the last event. An event can have no release.
 */
export function Regression({ issue, compact = false }: RegressionProps) {
    const { regressed_at: at, regressed_in_release: release } = issue;

    return (
        <span
            className={cn(
                // In a row, the badge and its text wrap as the other parts do.
                compact
                    ? 'contents'
                    : 'inline-flex max-w-full min-w-0 flex-wrap items-center gap-x-1.5',
            )}
        >
            <StatusBadge status="unresolved" regression />{' '}
            <span
                className={cn(
                    'inline-flex max-w-full min-w-0 items-center gap-1 text-body',
                    compact ? 'font-mono text-xs' : 'text-sm',
                )}
            >
                {release && (
                    <>
                        in{' '}
                        {compact ? (
                            <span title={release} className="max-w-32 truncate">
                                {shortRelease(release)}
                            </span>
                        ) : (
                            <ReleaseName value={release} />
                        )}{' '}
                    </>
                )}
                {release && at && <span aria-hidden="true">·</span>}
                {at && <Time plain={compact} value={at} />}
            </span>
        </span>
    );
}
