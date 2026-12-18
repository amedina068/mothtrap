import type { RefObject } from 'react';

import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import type { MutationOptions } from '@/hooks/use-mutation';
import { useMutation } from '@/hooks/use-mutation';
import { rotate } from '@/routes/projects/keys';
import type { ProjectKey } from '@/types/projects';

type RotateKeyDialogProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    projectId: number;
    /** Stays set while the dialog closes, so the title keeps the name. */
    projectKey: ProjectKey | null;
    /** Reads the new server token from the flash of the rotate. */
    onFlash: MutationOptions['onFlash'];
    fallbackFocus?: RefObject<HTMLElement | null>;
};

/** The word for the value of the key in the dialog text. */
function valueName(key: ProjectKey | null): string {
    switch (key?.kind) {
        case 'sentry':
            return 'DSN';
        case 'rustybar':
            return 'key';
        default:
            return 'token';
    }
}

function result(key: ProjectKey | null): string {
    const value = valueName(key);
    const once = key?.masked
        ? ` Mothtrap shows the new ${value} one time, so copy it at once.`
        : '';

    return `The old ${value} stops working within 5 seconds. Each SDK that uses it needs the new ${value}.${once}`;
}

/**
 * Asks before a rotate. A failed rotate keeps the dialog open, so
 * "Rotate the key" sends it again.
 */
export function RotateKeyDialog({
    open,
    onOpenChange,
    projectId,
    projectKey,
    onFlash,
    fallbackFocus,
}: RotateKeyDialogProps) {
    const { run, processing } = useMutation();

    return (
        <ConfirmDialog
            open={open}
            onOpenChange={onOpenChange}
            title={`Rotate the key ${projectKey?.name ?? ''}?`}
            description={result(projectKey)}
            confirmLabel="Rotate the key"
            processing={processing('rotate')}
            fallbackFocus={fallbackFocus}
            onConfirm={() => {
                if (projectKey) {
                    run(
                        'rotate',
                        rotate({ project: projectId, key: projectKey.id }),
                        {
                            preserveState: true,
                            onFlash,
                            onSuccess: () => onOpenChange(false),
                        },
                    );
                }
            }}
        />
    );
}
