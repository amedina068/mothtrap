import { Link, router } from '@inertiajs/react';
import { ChevronDown, ChevronUp, Keyboard } from 'lucide-react';
import { useMemo, useRef, useState } from 'react';
import { toast } from 'sonner';

import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { useHotkeys, type Hotkey } from '@/hooks/use-hotkeys';
import { issueNeighbors } from '@/lib/issue-history';
import { show as issueShow } from '@/routes/projects/issues';
import type { IssueSummary } from '@/types/issues';

type IssueShortcutsProps = {
    issue: Pick<IssueSummary, 'id' | 'project_id' | 'status'>;
    /** False for a member who can only read the issue. */
    canUpdate: boolean;
};

type Help = Pick<Hotkey, 'key' | 'label'>;

// 44 px on a touch screen (QA-mobile-2).
const STEP_CLASS =
    'pointer-coarse:size-11 aria-disabled:cursor-not-allowed aria-disabled:opacity-50 aria-disabled:hover:bg-card';

/** One toast for both ends: a second press does not add a second one. */
function sayEnd(message: string): void {
    toast(message, { id: 'issue-step' });
}

/**
 * The previous and the next issue of the last list, and the help of the
 * keyboard shortcuts. `IssueActions` runs the shortcuts of its own buttons.
 * If the person did not come from a list, the page has no steps.
 */
export function IssueShortcuts({ issue, canUpdate }: IssueShortcutsProps) {
    const [helpOpen, setHelpOpen] = useState(false);
    const beforeHelp = useRef<Element | null>(null);
    const neighbors = useMemo(
        () => issueNeighbors(issue.project_id, issue.id),
        [issue.project_id, issue.id],
    );
    const steps = neighbors
        ? [
              {
                  key: 'k',
                  label: 'Previous issue',
                  icon: ChevronUp,
                  target: neighbors.previous,
                  end: 'First issue of this page.',
              },
              {
                  key: 'j',
                  label: 'Next issue',
                  icon: ChevronDown,
                  target: neighbors.next,
                  end: 'Last issue of this page.',
              },
          ]
        : [];
    const href = (id: number) =>
        issueShow({ project: issue.project_id, issue: id }).url;

    const help: Help[] = [
        ...(canUpdate && issue.status === 'unresolved'
            ? [
                  { key: 'e', label: 'Resolve the issue' },
                  { key: 'm', label: 'Mute the issue until it gets worse' },
              ]
            : []),
        ...(canUpdate ? [{ key: 'a', label: 'Assign the issue' }] : []),
        ...(neighbors
            ? [
                  { key: 'j', label: 'Go to the next issue of the list' },
                  { key: 'k', label: 'Go to the previous issue of the list' },
              ]
            : []),
        { key: '?', label: 'Show the keyboard shortcuts' },
    ];

    useHotkeys([
        ...steps.map(({ key, label, target, end }) => ({
            key,
            label,
            run: () =>
                target === null ? sayEnd(end) : router.visit(href(target)),
        })),
        {
            key: '?',
            label: 'Show the keyboard shortcuts',
            run: () => setHelpOpen(true),
        },
    ]);

    return (
        <div className="flex items-center gap-1">
            {steps.map(({ key, label, icon: Icon, target, end }) =>
                target === null ? (
                    <Button
                        key={key}
                        variant="outline"
                        size="icon-sm"
                        className={STEP_CLASS}
                        aria-label={label}
                        aria-disabled="true"
                        title={end}
                        onClick={() => sayEnd(end)}
                    >
                        <Icon aria-hidden />
                    </Button>
                ) : (
                    <Button
                        key={key}
                        asChild
                        variant="outline"
                        size="icon-sm"
                        className={STEP_CLASS}
                    >
                        <Link
                            href={href(target)}
                            aria-label={label}
                            title={`${label} (${key})`}
                        >
                            <Icon aria-hidden />
                        </Link>
                    </Button>
                ),
            )}
            <Button
                variant="ghost"
                size="icon-sm"
                className="pointer-coarse:hidden"
                aria-label="Show the keyboard shortcuts"
                title="Show the keyboard shortcuts (?)"
                onClick={() => setHelpOpen(true)}
            >
                <Keyboard />
            </Button>
            <Dialog open={helpOpen} onOpenChange={setHelpOpen}>
                <DialogContent
                    // The dialog has no Radix trigger, so Radix gives the
                    // focus to the page body when it closes.
                    onOpenAutoFocus={() => {
                        beforeHelp.current = document.activeElement;
                    }}
                    onCloseAutoFocus={(event) => {
                        event.preventDefault();

                        if (beforeHelp.current instanceof HTMLElement) {
                            beforeHelp.current.focus();
                        }
                    }}
                >
                    <DialogHeader>
                        <DialogTitle>Keyboard shortcuts</DialogTitle>
                        <DialogDescription>
                            The shortcuts do not work while you type in a field.
                        </DialogDescription>
                    </DialogHeader>
                    <dl className="grid grid-cols-[auto_minmax(0,1fr)] items-baseline gap-x-4 gap-y-3 text-sm">
                        {help.map(({ key, label }) => (
                            <div key={key} className="contents">
                                <dt>
                                    <kbd className="rounded bg-muted px-1.5 py-0.5 font-mono text-xs text-foreground">
                                        {key}
                                    </kbd>
                                </dt>
                                <dd>{label}</dd>
                            </div>
                        ))}
                    </dl>
                </DialogContent>
            </Dialog>
        </div>
    );
}
