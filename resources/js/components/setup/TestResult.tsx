import { Link } from '@inertiajs/react';
import { CircleCheck } from 'lucide-react';

import { StepText } from '@/components/setup/StepText';

export type ErrorState = {
    status: 'received' | 'paused' | 'waiting';
    /** Null while no error arrived. */
    issueUrl: string | null;
    /** True when the page waits for one minute or more. */
    late: boolean;
};

/**
 * The state of the first error, near the step that sends it. The box at the
 * top of the page can be off the screen. It also announces each change, so
 * this text is not a live region.
 */
export function TestResult({
    state,
    checks,
}: {
    state: ErrorState;
    /** What to check when no error arrives. Backticks mark code. */
    checks: string[];
}) {
    if (state.status === 'received') {
        return (
            <p className="flex items-center gap-2 text-body sm:text-sm">
                <CircleCheck
                    aria-hidden
                    className="size-4 shrink-0 text-success"
                />
                <span>
                    Mothtrap received an error from this project.{' '}
                    {state.issueUrl && (
                        <Link
                            href={state.issueUrl}
                            className="rounded-sm font-medium text-primary underline underline-offset-4 focus-ring"
                        >
                            Read it
                        </Link>
                    )}
                </span>
            </p>
        );
    }

    if (state.status === 'paused') {
        return (
            <p className="text-body sm:text-sm">
                The updates are paused. Resume them at the top of the page.
            </p>
        );
    }

    return (
        <div className="flex flex-col gap-2 text-body sm:text-sm">
            <p className="flex items-center gap-2">
                <span
                    aria-hidden
                    className="mx-0.5 size-2.5 shrink-0 rounded-full bg-warning"
                />
                {state.late
                    ? 'No error arrived yet. Check these things:'
                    : 'Mothtrap waits for the error.'}
            </p>
            {state.late && (
                <ul className="flex list-disc flex-col gap-1 pl-9">
                    {checks.map((check) => (
                        <li key={check} className="break-words">
                            <StepText text={check} />
                        </li>
                    ))}
                </ul>
            )}
        </div>
    );
}
