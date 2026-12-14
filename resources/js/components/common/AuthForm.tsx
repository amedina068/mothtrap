import { Form } from '@inertiajs/react';
import type { ComponentProps, ReactNode } from 'react';

import { FormErrorAlert } from '@/components/common/FormErrorAlert';

type AuthFormState = {
    errors: Partial<Record<string, string>>;
    processing: boolean;
};

// The form fields are strings. A generic `typeof Form` loses the field
// names, and then `resetOnSuccess` accepts no field.
type AuthFormProps = Omit<
    ComponentProps<typeof Form<Record<string, string>>>,
    'children' | 'className'
> & {
    children: (state: AuthFormState) => ReactNode;
};

/**
 * The form of an auth page. It reads the errors of a failed submit to a
 * screen reader (`FormErrorAlert`) and gives the errors and the busy state
 * to the fields.
 */
export function AuthForm({ children, ...form }: AuthFormProps) {
    return (
        <Form {...form} className="flex flex-col gap-6">
            {({ errors, processing }) => (
                <>
                    <FormErrorAlert errors={errors} />
                    {children({ errors, processing })}
                </>
            )}
        </Form>
    );
}
