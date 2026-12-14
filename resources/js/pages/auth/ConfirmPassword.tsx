import { Head } from '@inertiajs/react';

import { AuthForm } from '@/components/common/AuthForm';
import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { store } from '@/routes/password/confirm';

export default function ConfirmPassword() {
    return (
        <AuthLayout
            title="Confirm your password"
            description="Enter your password again to continue. Then rustybar sends you back to the page. If you clicked a button there, click it again."
        >
            <Head title="Confirm your password" />

            <AuthForm {...store.form()} resetOnSuccess>
                {({ errors, processing }) => (
                    <>
                        <Field
                            name="password"
                            label="Password"
                            type="password"
                            required
                            autoComplete="current-password"
                            error={errors.password}
                        />
                        <Button
                            type="submit"
                            className="w-full"
                            loading={processing}
                        >
                            Confirm the password
                        </Button>
                    </>
                )}
            </AuthForm>
        </AuthLayout>
    );
}
