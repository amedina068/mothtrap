import type { ComponentProps } from 'react';

import type { FieldShellProps } from '@/components/common/Field';
import { FieldShell } from '@/components/common/Field';
import { NativeSelect } from '@/components/ui/native-select';

type SelectFieldProps = ComponentProps<typeof NativeSelect> &
    Omit<FieldShellProps, 'id' | 'children'> & {
        /** The form name. It is also the id, unless `id` is set. */
        name: string;
    };

/** A labeled native select. Give the options as `NativeSelectOption`. */
export function SelectField({
    name,
    id = name,
    label,
    hint,
    error,
    labelAddon,
    ...select
}: SelectFieldProps) {
    return (
        <FieldShell
            id={id}
            label={label}
            hint={hint}
            error={error}
            labelAddon={labelAddon}
        >
            {(control) => <NativeSelect name={name} {...control} {...select} />}
        </FieldShell>
    );
}
