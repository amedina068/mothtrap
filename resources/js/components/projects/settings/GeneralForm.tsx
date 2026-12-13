import { Field } from '@/components/common/Field';

export type PlatformOption = { value: string; label: string };

export type GeneralValues = { name: string; platform: string };

type GeneralFormProps = {
    data: GeneralValues;
    errors: Partial<Record<keyof GeneralValues, string>>;
    onChange: (field: keyof GeneralValues, value: string) => void;
    platforms: PlatformOption[];
    disabled?: boolean;
};

/**
 * The name and the platform of a project. The new project page and the
 * settings page use the same fields.
 */
export function GeneralForm({
    data,
    errors,
    onChange,
    platforms,
    disabled = false,
}: GeneralFormProps) {
    const hintId = 'platform-hint';
    const errorId = errors.platform ? 'platform-error' : undefined;

    return (
        <div className="flex flex-col gap-6">
            <Field
                name="name"
                label="Name"
                value={data.name}
                onChange={(event) => onChange('name', event.target.value)}
                error={errors.name}
                disabled={disabled}
                maxLength={255}
                placeholder="Checkout API"
                autoComplete="off"
            />

            <fieldset
                className="grid gap-2"
                disabled={disabled}
                aria-describedby={[hintId, errorId].filter(Boolean).join(' ')}
            >
                <legend className="mb-2 text-sm font-medium text-foreground">
                    Platform
                </legend>
                <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
                    {platforms.map((platform) => (
                        <label
                            key={platform.value}
                            className="flex min-h-10 cursor-pointer items-center justify-center rounded-md bg-card px-3 py-2 text-center text-sm text-body shadow-xs inset-ring inset-ring-input outline-offset-2 outline-ring transition-colors hover:bg-accent has-checked:font-medium has-checked:text-foreground has-checked:inset-ring-2 has-checked:inset-ring-primary has-focus-visible:outline-2 has-disabled:cursor-not-allowed has-disabled:opacity-50 dark:bg-foreground/5"
                        >
                            <input
                                type="radio"
                                name="platform"
                                value={platform.value}
                                checked={data.platform === platform.value}
                                onChange={() =>
                                    onChange('platform', platform.value)
                                }
                                className="sr-only"
                            />
                            {platform.label}
                        </label>
                    ))}
                </div>
                <p id={hintId} className="text-sm text-muted-foreground">
                    The platform picks the SDK snippets of the setup guide.
                </p>
                {errors.platform && (
                    <p id={errorId} className="text-sm text-destructive">
                        {errors.platform}
                    </p>
                )}
            </fieldset>
        </div>
    );
}
