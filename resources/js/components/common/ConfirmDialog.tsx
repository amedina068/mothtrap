import type { ReactNode, RefObject } from 'react';
import { useRef } from 'react';

import {
    AlertDialog,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';

type ConfirmDialogProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    /** Names the object, for example "Rotate the key Server key?" */
    title: string;
    /** Gives the result, for example "The old key stops working now." */
    description: string;
    /** A verb and an object, for example "Rotate the key". */
    confirmLabel: string;
    cancelLabel?: string;
    onConfirm: () => void;
    processing?: boolean;
    destructive?: boolean;
    /** Keeps the confirm button off, for example until a typed name matches. */
    confirmDisabled?: boolean;
    /** Extra content under the description, for example a field. */
    children?: ReactNode;
    /**
     * The button that gets the focus on close. Give it when a menu item opens
     * the dialog: the item is gone when the dialog closes.
     */
    openerRef?: RefObject<HTMLElement | null>;
    /**
     * Gets the focus on close when the element that opened the dialog is
     * gone, for example the delete button of a deleted row. Give it
     * `tabIndex={-1}`, for example on the page h1. The visit that removes
     * the row must use `preserveState`, or the page mounts again and the
     * ref points to the old element.
     */
    fallbackFocus?: RefObject<HTMLElement | null>;
};

/**
 * Asks before a dangerous action. Focus starts on Cancel. The dialog stays
 * open after a confirm, so the page closes it when its request succeeds.
 * While `processing` is on, the dialog cannot close. A page opens it without a
 * Radix trigger, so the dialog itself gives focus back on close.
 */
export function ConfirmDialog({
    open,
    onOpenChange,
    title,
    description,
    confirmLabel,
    cancelLabel = 'Cancel',
    onConfirm,
    processing = false,
    destructive = true,
    confirmDisabled = false,
    children,
    openerRef,
    fallbackFocus,
}: ConfirmDialogProps) {
    const returnFocus = useRef<Element | null>(null);

    return (
        <AlertDialog
            open={open}
            onOpenChange={(next) => {
                if (!processing) {
                    onOpenChange(next);
                }
            }}
        >
            <AlertDialogContent
                onOpenAutoFocus={() => {
                    returnFocus.current = document.activeElement;
                }}
                onCloseAutoFocus={(event) => {
                    event.preventDefault();

                    const opener = openerRef?.current ?? returnFocus.current;

                    if (opener instanceof HTMLElement && opener.isConnected) {
                        opener.focus();
                    } else {
                        fallbackFocus?.current?.focus();
                    }
                }}
            >
                <AlertDialogHeader>
                    <AlertDialogTitle className="text-base">
                        {title}
                    </AlertDialogTitle>
                    <AlertDialogDescription>
                        {description}
                    </AlertDialogDescription>
                </AlertDialogHeader>
                {children}
                <AlertDialogFooter>
                    <AlertDialogCancel disabled={processing}>
                        {cancelLabel}
                    </AlertDialogCancel>
                    <Button
                        variant={destructive ? 'destructive' : 'default'}
                        loading={processing}
                        disabled={confirmDisabled}
                        onClick={onConfirm}
                    >
                        {confirmLabel}
                    </Button>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
