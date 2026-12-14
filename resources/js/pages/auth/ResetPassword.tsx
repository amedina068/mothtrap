import { Form, Head } from '@inertiajs/react';

import { Field } from '@/components/common/Field';
import { FormErrorAlert } from '@/components/common/FormErrorAlert';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { update } from '@/routes/password';

type ResetPasswordProps = {
    token: string;
    email: string;
    /** The rules for a password manager, in the `passwordrules` format. */
    passwordRules: string;
};

export default function ResetPassword({
    token,
    email,
    passwordRules,
}: ResetPasswordProps) {
    // React has no type for this attribute. It renders it as is.
    const rules = { passwordrules: passwordRules };

    return (
        <AuthLayout
            title="Reset password"
            description="Enter a new password for your account."
        >
            <Head title="Reset password" />

            <Form
                {...update.form()}
                resetOnSuccess={['password', 'password_confirmation']}
                className="flex flex-col gap-6"
            >
                {({ errors, processing }) => (
                    <>
                        <FormErrorAlert errors={errors} />
                        <input type="hidden" name="token" value={token} />
                        {/* A token error comes back on this field. */}
                        <Field
                            name="email"
                            label="Email address"
                            type="email"
                            autoComplete="email"
                            defaultValue={email}
                            readOnly
                            error={errors.email}
                        />
                        <Field
                            name="password"
                            label="Password"
                            type="password"
                            required
                            autoComplete="new-password"
                            error={errors.password}
                            {...rules}
                        />
                        <Field
                            name="password_confirmation"
                            label="Confirm password"
                            type="password"
                            required
                            autoComplete="new-password"
                            error={errors.password_confirmation}
                            {...rules}
                        />
                        <Button
                            type="submit"
                            className="w-full"
                            loading={processing}
                        >
                            Reset the password
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
