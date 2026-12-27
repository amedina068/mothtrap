import type { PlatformOption } from '@/types/projects';

type PlatformFieldProps = {
    /** Null until a person or the first event sets it. */
    value: string | null;
    onChange: (value: string) => void;
    platforms: PlatformOption[];
    error?: string;
    disabled?: boolean;
};

/**
 * The platform of a project. The new project page and the settings page use
 * it. ARIA puts aria-invalid on the radio group, not on a radio.
 */
export function PlatformField({
    value,
    onChange,
    platforms,
    error,
    disabled = false,
}: PlatformFieldProps) {
    const hintId = 'platform-hint';
    const errorId = error ? 'platform-error' : undefined;

    return (
        <fieldset
            role="radiogroup"
            className="group/platforms grid gap-2"
            disabled={disabled}
            aria-labelledby="platform-legend"
            aria-describedby={[hintId, errorId].filter(Boolean).join(' ')}
            aria-invalid={error ? true : undefined}
        >
            <legend
                id="platform-legend"
                className="mb-2 text-sm font-medium text-foreground"
            >
                What is your app?
            </legend>
            <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
                {platforms.map((platform) => (
                    <label
                        key={platform.value}
                        className="flex min-h-10 cursor-pointer items-center justify-center rounded-md bg-card px-3 py-2 text-center text-sm text-body shadow-xs inset-ring inset-ring-input outline-offset-2 outline-ring transition-colors group-aria-invalid/platforms:inset-ring-destructive hover:bg-accent has-checked:font-medium has-checked:text-foreground has-checked:inset-ring-2 has-checked:inset-ring-primary has-focus-visible:outline-2 has-disabled:cursor-not-allowed has-disabled:opacity-50 dark:bg-foreground/5"
                    >
                        <input
                            type="radio"
                            name="platform"
                            value={platform.value}
                            checked={value === platform.value}
                            onChange={() => onChange(platform.value)}
                            className="sr-only"
                        />
                        {platform.label}
                    </label>
                ))}
            </div>
            <p id={hintId} className="text-sm text-muted-foreground">
                The setup guide opens with the steps for it. If you choose
                nothing, the first event sets it.
            </p>
            {error && (
                <p id={errorId} className="text-sm text-destructive">
                    {error}
                </p>
            )}
        </fieldset>
    );
}
