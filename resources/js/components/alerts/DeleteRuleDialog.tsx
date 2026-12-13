import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import type { AlertRule } from '@/types/alerts';

type DeleteRuleDialogProps = {
    /**
     * The last rule that the user chose to delete. It stays set after the
     * dialog closes, so the title does not change during the close.
     */
    rule: AlertRule | null;
    open: boolean;
    onOpenChange: (open: boolean) => void;
    onConfirm: (rule: AlertRule) => void;
    processing: boolean;
};

/**
 * Asks before the page deletes an alert rule. The dialog stays open after
 * a failed request, so the user can try again.
 */
export function DeleteRuleDialog({
    rule,
    open,
    onOpenChange,
    onConfirm,
    processing,
}: DeleteRuleDialogProps) {
    return (
        <ConfirmDialog
            open={open && rule !== null}
            onOpenChange={onOpenChange}
            title={`Delete the rule ${rule?.name ?? ''}?`}
            description="The rule stops at once. The channels stay."
            confirmLabel="Delete the rule"
            processing={processing}
            onConfirm={() => rule && onConfirm(rule)}
        />
    );
}
