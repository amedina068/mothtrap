import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import type { ConfirmRemovalDialogProps } from '@/hooks/use-confirm-removal';

type DeleteRuleDialogProps = ConfirmRemovalDialogProps & {
    /**
     * The name of the last rule that the user chose to delete. It stays set
     * after the dialog closes, so the title does not change during the close.
     */
    ruleName: string;
};

/**
 * Asks before the page deletes an alert rule. The dialog stays open after
 * a failed request, so the user can try again.
 */
export function DeleteRuleDialog({
    ruleName,
    ...dialog
}: DeleteRuleDialogProps) {
    return (
        <ConfirmDialog
            {...dialog}
            title={`Delete the rule ${ruleName}?`}
            description="The rule stops at once. The channels stay."
            confirmLabel="Delete the rule"
        />
    );
}
