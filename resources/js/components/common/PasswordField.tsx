import { useState, type ComponentProps } from 'react';

import { Field } from '@/components/common/Field';

type PasswordFieldProps = Omit<
    ComponentProps<typeof Field>,
    'type' | 'labelAddon'
>;

/** A password with a button that shows it, so a form needs it one time. */
export function PasswordField(props: PasswordFieldProps) {
    const [shown, setShown] = useState(false);

    return (
        <Field
            {...props}
            type={shown ? 'text' : 'password'}
            spellCheck={false}
            autoCapitalize="none"
            labelAddon={
                <button
                    type="button"
                    onClick={() => setShown((current) => !current)}
                    className="relative -my-1 rounded-sm px-1 py-1 text-sm font-medium text-primary underline-offset-4 focus-ring hover:underline pointer-coarse:after:absolute pointer-coarse:after:-inset-3"
                >
                    {shown ? 'Hide the password' : 'Show the password'}
                </button>
            }
        />
    );
}
