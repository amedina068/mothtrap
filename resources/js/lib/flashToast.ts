import { router } from '@inertiajs/react';
import { toast } from 'sonner';

let lastToastId: string | number | undefined;

/**
 * A bar at the bottom of the page sets this CSS variable on the root
 * element to its height while it shows. The toasts then show above the
 * bar and do not cover its buttons (T-061a).
 */
export const TOAST_LIFT = '--toast-lift';

/** The Toaster offsets: the Sonner defaults (24 px, 16 px) plus the lift. */
export const TOASTER_OFFSETS = {
    offset: { bottom: `calc(24px + var(${TOAST_LIFT}, 0px))` },
    mobileOffset: { bottom: `calc(16px + var(${TOAST_LIFT}, 0px))` },
};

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
