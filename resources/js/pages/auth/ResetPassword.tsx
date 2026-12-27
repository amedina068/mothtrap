import { Head } from '@inertiajs/react';

import { AuthForm } from '@/components/common/AuthForm';
import { Field } from '@/components/common/Field';
import { PasswordField } from '@/components/common/PasswordField';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { update } from '@/routes/password';

type ResetPasswordProps = {
    token: string;
    email: string;
    /** The rules for a password manager, in the `passwordrules` format. */
    passwordRules: string;
    /** The same rules in words. Null when each password is good. */
    passwordHint: string | null;
};

export default function ResetPassword({
    token,
    email,
    passwordRules,
    passwordHint,
}: ResetPasswordProps) {
    return (
        <AuthLayout title="Reset password">
            <Head title="Reset password" />

            <AuthForm {...update.form()} resetOnSuccess={['password']}>
                {({ errors, processing }) => (
                    <>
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
                        <PasswordField
                            name="password"
                            label="New password"
                            required
                            autoComplete="new-password"
                            hint={passwordHint}
                            error={errors.password}
                            {...{ passwordrules: passwordRules }}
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
            </AuthForm>
        </AuthLayout>
    );
}
