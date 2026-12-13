import { router } from '@inertiajs/react';
import { toast } from 'sonner';

let lastToastId: string | number | undefined;

export function initializeFlashToast(): void {
    router.on('flash', (event) => {
        const data = event.detail.flash.toast;

        if (!data) {
            return;
        }

        lastToastId = toast[data.type](data.message);
    });
}

/**
 * The id of the toast of the last flash. The `onFlash` callback of a visit
 * runs after this handler, so it can update this toast, for example to add
 * an Undo action.
 */
export function flashToastId(): string | number | undefined {
    return lastToastId;
}
