import type { RefObject } from 'react';

import { ConfirmDialog } from '@/components/common/ConfirmDialog';

type DeleteRuleDialogProps = {
    /**
     * The name of the last rule that the user chose to delete. It stays set
     * after the dialog closes, so the title does not change during the close.
     */
    ruleName: string;
    open: boolean;
    onOpenChange: (open: boolean) => void;
    onConfirm: () => void;
    processing: boolean;
    /** Gets the focus after the delete removes the row of the rule. */
    fallbackFocus: RefObject<HTMLElement | null>;
};

/**
 * Asks before the page deletes an alert rule. The dialog stays open after
 * a failed request, so the user can try again.
 */
export function DeleteRuleDialog({
    ruleName,
    open,
    onOpenChange,
    onConfirm,
    processing,
    fallbackFocus,
}: DeleteRuleDialogProps) {
    return (
        <ConfirmDialog
            open={open}
            onOpenChange={onOpenChange}
            title={`Delete the rule ${ruleName}?`}
            description="The rule stops at once. The channels stay."
            confirmLabel="Delete the rule"
            processing={processing}
            onConfirm={onConfirm}
            fallbackFocus={fallbackFocus}
        />
    );
}
