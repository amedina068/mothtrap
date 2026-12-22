import { BellOff, Check, ChevronDown, RotateCcw, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

import { BulkAssignMenu } from '@/components/issues/list/BulkAssignMenu';
import { MuteMenuItems } from '@/components/issues/MuteMenuItems';
import {
    MuteUntilDialog,
    muteUntilError,
} from '@/components/issues/MuteUntilDialog';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useMutation, type IssueStateOptions } from '@/hooks/use-mutation';
import { TOAST_LIFT } from '@/lib/flashToast';
import type { IssueStatusFilter } from '@/lib/issue-filters';
import type { IssueStateChange } from '@/lib/issue-state';
import { TOUCH } from '@/lib/touch';
import type { IssueRow } from '@/types/issues';
import type { Member } from '@/types/members';

type BulkBarProps = {
    projectId: number;
    /** The status tab. It sets which actions show. */
    status: IssueStatusFilter;
    /** The selected rows, in the order of the page. */
    issues: IssueRow[];
    /** The deferred `members` prop. Undefined until it loads. */
    members: Member[] | undefined;
    onClear: () => void;
    /** Runs after a change lands, with the ids that it changed. */
    onChanged: (ids: number[]) => void;
    /** Runs when the user clicks Undo, with the ids that it restores. */
    onUndo: (ids: number[]) => void;
};

function issueCount(count: number): string {
    return `${count} issue${count === 1 ? '' : 's'}`;
}

/**
 * The actions for the selected issues of the page. Each change shows a
 * toast with Undo. All controls wait for the running request, because a
 * second visit cancels the first one and its Undo toast. The live region
 * stays in the page, so a screen reader hears the bar when it shows.
 */
export function BulkBar({
    projectId,
    status,
    issues,
    members,
    onClear,
    onChanged,
    onUndo,
}: BulkBarProps) {
    const { processing, changeIssueState } = useMutation();
    const muteButton = useRef<HTMLButtonElement>(null);
    const [dateOpen, setDateOpen] = useState(false);
    const [dateError, setDateError] = useState<string>();
    const busy = processing();
    const count = issueCount(issues.length);
    const section = useRef<HTMLElement>(null);
    const shown = issues.length > 0;

    // While the bar shows, the toasts show above it (T-061a). The bar
    // wraps to two rows on a phone, so its height can change.
    useEffect(() => {
        const element = section.current;
        const root = document.documentElement.style;

        if (!shown || !element || typeof ResizeObserver === 'undefined') {
            return;
        }

        const observer = new ResizeObserver(() =>
            root.setProperty(TOAST_LIFT, `${element.offsetHeight}px`),
        );
        observer.observe(element);

        return () => {
            observer.disconnect();
            root.removeProperty(TOAST_LIFT);
        };
    }, [shown]);

    const change = (
        key: string,
        next: IssueStateChange,
        options: IssueStateOptions = {},
    ) => {
        const ids = issues.map((issue) => issue.id);

        changeIssueState(key, projectId, issues, next, {
            ...options,
            onSuccess: (page) => {
                options.onSuccess?.(page);
                onChanged(ids);
            },
            onUndo: () => onUndo(ids),
        });
    };

    const mute = (mutedUntil: string | null) =>
        change('mute', { status: 'muted', muted_until: mutedUntil });

    const unresolve = (
        <Button
            size="sm"
            variant="outline"
            className={TOUCH}
            loading={processing('unresolve')}
            disabled={busy}
            onClick={() => change('unresolve', { status: 'unresolved' })}
        >
            {!busy && <RotateCcw />}
            {status === 'muted' ? 'Unmute' : 'Unresolve'} {count}
        </Button>
    );

    return (
        <>
            <p role="status" className="sr-only">
                {issues.length > 0 ? `${count} selected.` : ''}
            </p>
            {shown && (
                <section
                    ref={section}
                    aria-label="Bulk actions"
                    className="sticky bottom-0 z-10 flex flex-wrap items-center gap-2 rounded-lg bg-popover p-2 shadow-lg ring-1 ring-edge"
                >
                    {(status === 'unresolved' || status === 'all') && (
                        <>
                            <Button
                                size="sm"
                                className={TOUCH}
                                loading={processing('resolve')}
                                disabled={busy}
                                onClick={() =>
                                    change('resolve', { status: 'resolved' })
                                }
                            >
                                {!busy && <Check />} Resolve {count}
                            </Button>
                            <DropdownMenu modal={false}>
                                <DropdownMenuTrigger asChild>
                                    <Button
                                        ref={muteButton}
                                        size="sm"
                                        variant="outline"
                                        className={TOUCH}
                                        loading={processing('mute')}
                                        disabled={busy}
                                    >
                                        {!busy && <BellOff />} Mute
                                        <ChevronDown />
                                    </Button>
                                </DropdownMenuTrigger>
                                <DropdownMenuContent align="start">
                                    <MuteMenuItems
                                        onMute={mute}
                                        onPickDate={() => {
                                            setDateError(undefined);
                                            setDateOpen(true);
                                        }}
                                    />
                                </DropdownMenuContent>
                            </DropdownMenu>
                        </>
                    )}
                    {status !== 'unresolved' && unresolve}
                    <BulkAssignMenu
                        members={members}
                        loading={processing('assign')}
                        disabled={busy}
                        onAssign={(id) => change('assign', { assignee_id: id })}
                    />
                    <Button
                        size="icon-sm"
                        variant="ghost"
                        className="ml-auto pointer-coarse:size-11"
                        aria-label="Clear the selection"
                        disabled={busy}
                        onClick={onClear}
                    >
                        <X />
                    </Button>
                </section>
            )}
            <MuteUntilDialog
                open={dateOpen}
                onOpenChange={setDateOpen}
                processing={busy}
                error={dateError}
                onSubmit={(mutedUntil) =>
                    change(
                        'mute',
                        { status: 'muted', muted_until: mutedUntil },
                        {
                            onSuccess: () => setDateOpen(false),
                            onError: (errors) =>
                                setDateError(muteUntilError(errors)),
                        },
                    )
                }
                onCloseAutoFocus={(event) => {
                    // After a mute, the rows can leave the page with the
                    // bar. The page then moves the focus to the next row.
                    event.preventDefault();
                    muteButton.current?.focus();
                }}
            />
        </>
    );
}
