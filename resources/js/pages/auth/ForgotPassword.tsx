import { Form, Head, Link } from '@inertiajs/react';

import { Field } from '@/components/common/Field';
import { FormErrorAlert } from '@/components/common/FormErrorAlert';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { login } from '@/routes';
import { email } from '@/routes/password';

type ForgotPasswordProps = {
    status?: string;
};

export default function ForgotPassword({ status }: ForgotPasswordProps) {
    return (
        <AuthLayout
            title="Forgot password"
            description="Enter your email address. rustybar sends you a link to reset your password."
            status={status}
        >
            <Head title="Forgot password" />

            <Form {...email.form()} className="flex flex-col gap-6">
                {({ errors, processing }) => (
                    <>
                        <FormErrorAlert errors={errors} />
                        <Field
                            name="email"
                            label="Email address"
                            type="email"
                            required
                            autoComplete="email"
                            placeholder="email@example.com"
                            error={errors.email}
                        />
                        <Button
                            type="submit"
                            className="w-full"
                            loading={processing}
                        >
                            Send the reset link
                        </Button>
                    </>
                )}
            </Form>

            <p className="text-center text-sm text-muted-foreground">
                Or, return to{' '}
                <Link
                    href={login()}
                    className="rounded-sm text-foreground underline underline-offset-4 focus-ring outline-none"
                >
                    log in
                </Link>
            </p>
        </AuthLayout>
    );
}
