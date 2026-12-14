import { Form, Head } from '@inertiajs/react';

import { Field } from '@/components/common/Field';
import { FormErrorAlert } from '@/components/common/FormErrorAlert';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { store } from '@/routes/password/confirm';

export default function ConfirmPassword() {
    return (
        <AuthLayout
            title="Confirm your password"
            description="rustybar asks for your password again before a change to the security of your account."
        >
            <Head title="Confirm your password" />

            <Form
                {...store.form()}
                resetOnSuccess
                className="flex flex-col gap-6"
            >
                {({ errors, processing }) => (
                    <>
                        <FormErrorAlert errors={errors} />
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
            </Form>
        </AuthLayout>
    );
}
