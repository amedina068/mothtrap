import { useState } from 'react';

import { SelectField } from '@/components/common/SelectField';
import { NativeSelectOption } from '@/components/ui/native-select';
import { roleLabel } from '@/lib/members';
import type { MemberRow } from '@/types/members';

type RoleSelectProps = {
    member: MemberRow;
    /** The roles that the user can give. */
    roles: string[];
    /** Sends the change. The select calls `done` when the request ends. */
    onChange: (role: string, done: () => void) => void;
};

/**
 * The role of one member. The select shows the chosen role while the
 * request runs. When the request ends, it shows the role of the props
 * again: the new role, or the old role if the server refused the change.
 */
export function RoleSelect({ member, roles, onChange }: RoleSelectProps) {
    const [pending, setPending] = useState<string | null>(null);

    return (
        <SelectField
            name={`role-${member.id}`}
            label="Role"
            aria-label={`Role of ${member.name}`}
            className="w-36"
            value={pending ?? member.role}
            onChange={(event) => {
                setPending(event.target.value);
                onChange(event.target.value, () => setPending(null));
            }}
        >
            {roles.map((role) => (
                <NativeSelectOption key={role} value={role}>
                    {roleLabel(role)}
                </NativeSelectOption>
            ))}
        </SelectField>
    );
}
