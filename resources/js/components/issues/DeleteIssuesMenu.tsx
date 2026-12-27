import type { UrlMethodPair } from '@inertiajs/core';
import { ChevronDown, Trash2 } from 'lucide-react';
import { useRef, useState, type RefObject } from 'react';

import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useMutation } from '@/hooks/use-mutation';
import { formatNumber } from '@/lib/format';
import { rememberDelete } from '@/lib/issue-history';
import { TOUCH } from '@/lib/touch';

type DeletedIssue = { id: number; short_id: string; times_seen: number };

/** What goes away, and what happens with the next event. */
export function deleteWords(issues: DeletedIssue[], discard: boolean) {
    const events = issues.reduce((sum, issue) => sum + issue.times_seen, 0);
    const one = issues.length === 1;
    const object = one
        ? `the issue ${issues[0].short_id}`
        : `${issues.length} issues`;
    const next = one ? 'this error' : 'these errors';

    return {
        title: discard ? `Delete ${object} and discard?` : `Delete ${object}?`,
        description: [
            `${one ? 'The issue' : 'The issues'} and ${formatNumber(events)} ${events === 1 ? 'event' : 'events'} go away, with the comments and the activity. You cannot undo this.`,
            discard
                ? `Mothtrap counts the next events of ${next}, but it does not store them and sends no alert. The issue list has a link to the discarded errors, where you can stop the discard. ${one ? 'The title and the culprit stay' : 'The titles and the culprits stay'} on the page of the discarded errors until then. A delete with no discard removes them too.`
                : `The next event of ${next} makes a new issue.`,
        ].join(' '),
        confirm: discard
            ? 'Delete and discard'
            : one
              ? 'Delete the issue'
              : 'Delete the issues',
    };
}

type DeleteIssuesMenuProps = {
    issues: DeletedIssue[];
    route: UrlMethodPair;
    /** True when the route takes the ids of the issues. */
    bulk?: boolean;
    /** The query string of the list to go to, for the delete on the issue page. */
    list?: () => string;
    /** Another request of the toolbar runs. */
    disabled: boolean;
    onDeleted?: (ids: number[]) => void;
    /** Gets the focus when the delete removes this menu. */
    fallbackFocus?: RefObject<HTMLElement | null>;
};

/** "Delete" with its two choices. Each one asks first. */
export function DeleteIssuesMenu({
    issues,
    route,
    bulk = false,
    list,
    disabled,
    onDeleted,
    fallbackFocus,
}: DeleteIssuesMenuProps) {
    const { run, processing } = useMutation();
    const menuButton = useRef<HTMLButtonElement>(null);
    const [open, setOpen] = useState(false);
    const [discard, setDiscard] = useState(false);
    const words = deleteWords(issues, discard);

    function ask(withDiscard: boolean): void {
        setDiscard(withDiscard);
        setOpen(true);
    }

    function confirm(): void {
        const ids = issues.map((issue) => issue.id);

        run('delete', route, {
            data: bulk ? { ids, discard } : { discard, list: list?.() },
            preserveState: bulk,
            // The list replaces the page of the deleted issue in the history.
            replace: true,
            onSuccess: () => {
                rememberDelete();
                setOpen(false);
                onDeleted?.(ids);
            },
        });
    }

    return (
        <>
            <DropdownMenu modal={false}>
                <DropdownMenuTrigger asChild>
                    <Button
                        ref={menuButton}
                        size="sm"
                        variant="outline"
                        className={`text-destructive ${TOUCH} pointer-coarse:min-w-11`}
                        disabled={disabled}
                    >
                        <Trash2 />
                        {/* The actions stay in two rows on a phone. */}
                        <span className="max-sm:sr-only">Delete</span>
                        <ChevronDown className="max-sm:hidden" />
                    </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="start" className="w-72">
                    <DropdownMenuItem onSelect={() => ask(false)}>
                        <div className="grid">
                            <span>Delete…</span>
                            <span className="text-xs text-muted-foreground">
                                The next event makes a new issue.
                            </span>
                        </div>
                    </DropdownMenuItem>
                    <DropdownMenuItem onSelect={() => ask(true)}>
                        <div className="grid">
                            <span>Delete and discard…</span>
                            <span className="text-xs text-muted-foreground">
                                The next events are counted and not stored.
                            </span>
                        </div>
                    </DropdownMenuItem>
                </DropdownMenuContent>
            </DropdownMenu>
            <ConfirmDialog
                open={open}
                onOpenChange={setOpen}
                title={words.title}
                description={words.description}
                confirmLabel={words.confirm}
                processing={processing('delete')}
                onConfirm={confirm}
                openerRef={menuButton}
                fallbackFocus={fallbackFocus}
            />
        </>
    );
}
