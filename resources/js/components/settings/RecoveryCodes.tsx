import type { RefObject } from 'react';

import { Banner } from '@/components/common/Banner';
import { CopyButton } from '@/components/common/CopyButton';
import { ErrorState } from '@/components/common/ErrorState';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Skeleton } from '@/components/ui/skeleton';
import { useSecretRequest } from '@/hooks/use-secret-request';
import { requestJson } from '@/lib/two-factor-requests';
import { recoveryCodes } from '@/routes/two-factor';

type RecoveryCodesStepProps = {
    title: string;
    description: string;
    onDone: () => void;
};

/**
 * The recovery codes in a dialog. It loads the codes when it mounts, so
 * only the flow that makes the codes shows them. The codes leave the DOM
 * when the dialog closes.
 */
export function RecoveryCodesStep({
    title,
    description,
    onDone,
}: RecoveryCodesStepProps) {
    const codes = useSecretRequest(() =>
        requestJson<string[]>(recoveryCodes()),
    );

    return (
        <>
            <DialogHeader>
                <DialogTitle>{title}</DialogTitle>
                <DialogDescription>{description}</DialogDescription>
            </DialogHeader>
            <div className="flex flex-col gap-4 text-body sm:text-sm">
                <p>
                    If you lose your phone, log in with one of these codes. Each
                    code works one time. Save the codes in a password manager
                    now. rustybar does not show them again.
                </p>
                {codes.missing ? (
                    <Banner
                        variant="destructive"
                        title="The recovery codes are not available now."
                    >
                        rustybar shows the codes only right after it makes them.
                        Close this window, then make new recovery codes.
                    </Banner>
                ) : codes.failure ? (
                    <ErrorState
                        title="The recovery codes did not load."
                        description={codes.failure}
                        onRetry={codes.retry}
                    />
                ) : codes.data ? (
                    <div className="flex items-start gap-1 rounded-md bg-muted py-2 pr-0.5 pl-3">
                        <ul
                            aria-label="Recovery codes"
                            className="grid flex-1 gap-1 font-mono text-[0.8125rem] text-foreground sm:grid-cols-2"
                        >
                            {codes.data.map((code) => (
                                <li key={code}>{code}</li>
                            ))}
                        </ul>
                        <CopyButton
                            value={codes.data.join('\n')}
                            label="Copy the recovery codes"
                        />
                    </div>
                ) : (
                    <Skeleton className="h-28" />
                )}
                <p className="text-muted-foreground">
                    If you lose the phone and the codes, an admin of the server
                    can turn off two-factor authentication for you.
                </p>
            </div>
            <DialogFooter>
                <Button onClick={onDone}>I saved the codes</Button>
            </DialogFooter>
        </>
    );
}

type RecoveryCodesDialogProps = {
    open: boolean;
    onClose: () => void;
    /** Gets the focus when the dialog closes. */
    focusAfterClose: RefObject<HTMLElement | null>;
};

/** Shows the new codes after "Make new recovery codes". */
export function RecoveryCodesDialog({
    open,
    onClose,
    focusAfterClose,
}: RecoveryCodesDialogProps) {
    return (
        <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
            <DialogContent
                className="max-h-[calc(100svh-2rem)] overflow-y-auto"
                onCloseAutoFocus={(event) => {
                    event.preventDefault();
                    focusAfterClose.current?.focus();
                }}
            >
                <RecoveryCodesStep
                    title="Save your new recovery codes"
                    description="The old recovery codes do not work now."
                    onDone={onClose}
                />
            </DialogContent>
        </Dialog>
    );
}
