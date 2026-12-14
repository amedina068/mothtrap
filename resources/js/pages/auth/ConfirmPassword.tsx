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
            description="Enter your password again to continue. Then rustybar sends you back to the page. If you clicked a button there, click it again."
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
