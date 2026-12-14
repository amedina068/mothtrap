import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';

export type ShortcutHelp = {
    key: string;
    label: string;
    /** The visible control that does the same action. */
    button: string;
};

type ShortcutsDialogProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    shortcuts: readonly ShortcutHelp[];
};

/** The keyboard shortcuts of the page, and the button for each one. */
export function ShortcutsDialog({
    open,
    onOpenChange,
    shortcuts,
}: ShortcutsDialogProps) {
    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle>Keyboard shortcuts</DialogTitle>
                    <DialogDescription>
                        The shortcuts do not work while you type in a field or a
                        menu is open. Each one has a button that does the same
                        action.
                    </DialogDescription>
                </DialogHeader>
                <dl className="flex flex-col divide-y divide-border text-sm">
                    {shortcuts.map((shortcut) => (
                        <div
                            key={shortcut.key}
                            className="grid grid-cols-[3rem_minmax(0,1fr)] items-baseline gap-x-3 py-2"
                        >
                            <dt>
                                <kbd className="rounded border border-border bg-muted px-1.5 py-0.5 font-mono text-xs text-foreground">
                                    {shortcut.key}
                                </kbd>
                            </dt>
                            <dd className="flex flex-col gap-0.5">
                                <span className="text-foreground">
                                    {shortcut.label}
                                </span>
                                <span className="text-muted-foreground">
                                    Button: {shortcut.button}
                                </span>
                            </dd>
                        </div>
                    ))}
                </dl>
            </DialogContent>
        </Dialog>
    );
}
