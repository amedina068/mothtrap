import type { RefObject } from 'react';

import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { useMutation } from '@/hooks/use-mutation';
import { destroy } from '@/routes/channels';
import type { Channel } from '@/types/channels';

type DeleteChannelDialogProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    /** Stays set while the dialog closes, so the title keeps the name. */
    channel: Channel | null;
    /** Gets the focus after the delete, because the row and its button are gone. */
    fallbackFocus: RefObject<HTMLElement | null>;
};

function result(rules: number): string {
    if (rules === 0) {
        return 'No alert rule sends here. You cannot undo the delete.';
    }

    const subject =
        rules === 1 ? '1 alert rule stops' : `${rules} alert rules stop`;

    return `${subject} sending here. The rules stay. You cannot undo the delete.`;
}

export function DeleteChannelDialog({
    open,
    onOpenChange,
    channel,
    fallbackFocus,
}: DeleteChannelDialogProps) {
    const { run, processing } = useMutation();

    return (
        <ConfirmDialog
            open={open}
            onOpenChange={onOpenChange}
            title={`Delete ${channel?.name ?? 'the channel'}?`}
            description={result(channel?.rules_count ?? 0)}
            confirmLabel="Delete the channel"
            processing={processing('delete')}
            fallbackFocus={fallbackFocus}
            onConfirm={() => {
                if (channel) {
                    // preserveState keeps the page mounted, so the h1 ref stays valid.
                    run('delete', destroy(channel.id), {
                        preserveState: true,
                        onSuccess: () => onOpenChange(false),
                    });
                }
            }}
        />
    );
}
