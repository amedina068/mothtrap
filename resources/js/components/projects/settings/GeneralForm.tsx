import { Field } from '@/components/common/Field';
import { PlatformField } from '@/components/projects/settings/PlatformField';
import type { GeneralValues, PlatformOption } from '@/types/projects';

type GeneralFormProps = {
    data: GeneralValues;
    errors: Partial<Record<keyof GeneralValues, string>>;
    onChange: (field: keyof GeneralValues, value: string) => void;
    platforms: PlatformOption[];
    disabled?: boolean;
};

/** The name and the platform of a new project. The platform is optional. */
export function GeneralForm({
    data,
    errors,
    onChange,
    platforms,
    disabled = false,
}: GeneralFormProps) {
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

            <PlatformField
                value={data.platform}
                onChange={(value) => onChange('platform', value)}
                platforms={platforms}
                error={errors.platform}
                disabled={disabled}
            />
        </div>
    );
}
