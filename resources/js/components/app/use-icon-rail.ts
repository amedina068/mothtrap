import { useSidebar } from '@/components/ui/sidebar';

/**
 * True when the sidebar is a rail of icons with no labels: a collapsed
 * sidebar on a wide screen. Menus then open to the right, and the buttons
 * get a tooltip. Add a tooltip only on the rail, because a hidden tooltip
 * still takes the first Escape.
 */
export function useIconRail(): boolean {
    const { isMobile, state } = useSidebar();

    return !isMobile && state === 'collapsed';
}
