import type { RefObject } from 'react';

import { Banner } from '@/components/common/Banner';
import { CopyButton } from '@/components/common/CopyButton';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';

/** The flash key of the recovery codes. */
export const RECOVERY_CODES_FLASH = 'recovery_codes';

/**
 * The recovery codes in the flash of a page: the server sends them one
 * time, after the setup confirm and after "Make new recovery codes".
 */
export function flashedRecoveryCodes(page: {
    flash?: Record<string, unknown>;
}): string[] | null {
    const codes = page.flash?.[RECOVERY_CODES_FLASH];

    return Array.isArray(codes) &&
        codes.length > 0 &&
        codes.every((code) => typeof code === 'string')
        ? codes
        : null;
}

type RecoveryCodesStepProps = {
    title: string;
    description: string;
    /** The codes from the flash, or null when the flash had none. */
    codes: string[] | null;
    onDone: () => void;
};

/**
 * The recovery codes in a dialog. The server shows the codes one time, in
 * the flash of the request that made them. The page keeps them only in
 * state, so they leave the DOM when the dialog closes.
 */
export function RecoveryCodesStep({
    title,
    description,
    codes,
    onDone,
}: RecoveryCodesStepProps) {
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
                    now. Mothtrap does not show them again.
                </p>
                {codes ? (
                    <div className="flex items-start gap-1 rounded-md bg-muted py-2 pr-0.5 pl-3">
                        <ul
                            aria-label="Recovery codes"
                            className="grid flex-1 gap-1 font-mono text-[0.8125rem] text-foreground sm:grid-cols-2"
                        >
                            {codes.map((code) => (
                                <li key={code}>{code}</li>
                            ))}
                        </ul>
                        <CopyButton
                            value={codes.join('\n')}
                            label="Copy the recovery codes"
                        />
                    </div>
                ) : (
                    <Banner
                        variant="destructive"
                        title="The recovery codes are not available now."
                    >
                        Mothtrap shows the codes only right after it makes them.
                        Close this window, then make new recovery codes.
                    </Banner>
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
    /** The new codes from the flash of the regenerate request. */
    codes: string[] | null;
    onClose: () => void;
    /** Gets the focus when the dialog closes. */
    focusAfterClose: RefObject<HTMLElement | null>;
};

/** Shows the new codes after "Make new recovery codes". */
export function RecoveryCodesDialog({
    open,
    codes,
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
                    codes={codes}
                    onDone={onClose}
                />
            </DialogContent>
        </Dialog>
    );
}
