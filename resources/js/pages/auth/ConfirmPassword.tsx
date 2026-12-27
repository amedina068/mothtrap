import { Head } from '@inertiajs/react';

import { AuthForm } from '@/components/common/AuthForm';
import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { store } from '@/routes/password/confirm';

type ConfirmPasswordProps = {
    /** True when a button sent the person here. The action did not run. */
    interrupted?: boolean;
};

export default function ConfirmPassword({
    interrupted = false,
}: ConfirmPasswordProps) {
    return (
        <AuthLayout
            title="Confirm your password"
            description={
                interrupted
                    ? 'Enter your password to continue. Then fill in the form or click the button again.'
                    : 'Enter your password to continue.'
            }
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
