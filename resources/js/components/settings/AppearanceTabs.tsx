import { Monitor, Moon, Sun } from 'lucide-react';
import { useState } from 'react';

import { applyAppearance, storedAppearance } from '@/lib/theme';
import { cn } from '@/lib/utils';
import type { Appearance } from '@/types/ui';

const OPTIONS = [
    { value: 'light', label: 'Light', Icon: Sun },
    { value: 'dark', label: 'Dark', Icon: Moon },
    { value: 'system', label: 'System', Icon: Monitor },
] as const;

/** Keeps the choice for a year. The root view reads it before the first paint. */
const COOKIE_MAX_AGE = 365 * 24 * 60 * 60;

/** Saves the appearance in local storage and in the plain `appearance` cookie. */
export function saveAppearance(appearance: Appearance): void {
    try {
        localStorage.setItem('appearance', appearance);
    } catch {
        // A private window can block the storage. The cookie still works.
    }

    document.cookie = `appearance=${appearance};path=/;max-age=${COOKIE_MAX_AGE};SameSite=Lax`;
    applyAppearance(appearance);
}

/**
 * The theme choice as a radio group: light, dark or the system setting.
 * The choice applies at once and stays after a reload.
 */
export function AppearanceTabs() {
    const [appearance, setAppearance] = useState<Appearance>(storedAppearance);

    function choose(value: Appearance): void {
        setAppearance(value);
        saveAppearance(value);
    }

    return (
        <div
            role="radiogroup"
            aria-label="Theme"
            className="inline-flex w-fit flex-wrap gap-1 rounded-lg bg-muted p-1"
        >
            {OPTIONS.map(({ value, label, Icon }) => (
                <label
                    key={value}
                    className={cn(
                        'flex h-10 cursor-pointer items-center gap-2 rounded-md px-3.5 text-sm font-medium has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-ring motion-safe:transition-colors',
                        appearance === value
                            ? 'bg-background text-foreground shadow-xs'
                            : 'text-muted-foreground hover:bg-background/60 hover:text-foreground',
                    )}
                >
                    <input
                        type="radio"
                        name="appearance"
                        value={value}
                        checked={appearance === value}
                        onChange={() => choose(value)}
                        className="sr-only"
                    />
                    <Icon aria-hidden="true" className="size-4" />
                    {label}
                </label>
            ))}
        </div>
    );
}
