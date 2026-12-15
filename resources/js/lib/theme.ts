import type { Appearance, ResolvedAppearance } from '@/types/ui';

const darkQuery = (): MediaQueryList =>
    window.matchMedia('(prefers-color-scheme: dark)');

export function storedAppearance(): Appearance {
    let value: string | null = null;

    try {
        value = localStorage.getItem('appearance');
    } catch {
        // A private window can block the storage.
    }

    return value === 'light' || value === 'dark' ? value : 'system';
}

export function resolveAppearance(
    appearance: Appearance = storedAppearance(),
): ResolvedAppearance {
    if (appearance === 'system') {
        return darkQuery().matches ? 'dark' : 'light';
    }

    return appearance;
}

export function applyAppearance(appearance: Appearance): void {
    document.documentElement.classList.toggle(
        'dark',
        resolveAppearance(appearance) === 'dark',
    );
}

/**
 * Applies the saved appearance, and follows the system setting while the
 * saved appearance is "system".
 */
export function initializeTheme(): void {
    applyAppearance(storedAppearance());

    darkQuery().addEventListener('change', () =>
        applyAppearance(storedAppearance()),
    );
}
