import { Form, Head, Link } from '@inertiajs/react';

import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';
import { Spinner } from '@/components/ui/spinner';
import AuthLayout from '@/layouts/AuthLayout';
import { store } from '@/routes/login';
import { request } from '@/routes/password';

type LoginProps = {
    status?: string;
    canResetPassword: boolean;
};

export default function Login({ status, canResetPassword }: LoginProps) {
    return (
        <AuthLayout
            title="Log in"
            description="Enter your email address and password."
        >
            <Head title="Log in" />

            {status && (
                <p
                    role="status"
                    className="rounded-md bg-muted px-4 py-3 text-center text-sm font-medium"
                >
                    {status}
                </p>
            )}

            <Form
                {...store.form()}
                resetOnSuccess={['password']}
                className="flex flex-col gap-6"
            >
                {({ errors, processing }) => (
                    <>
                        <Field
                            name="email"
                            label="Email address"
                            type="email"
                            required
                            autoComplete="email"
                            placeholder="email@example.com"
                            error={errors.email}
                        />

                        <Field
                            name="password"
                            label="Password"
                            type="password"
                            required
                            autoComplete="current-password"
                            error={errors.password}
                            labelAddon={
                                canResetPassword && (
                                    <Link
                                        href={request()}
                                        className="rounded-sm text-sm text-muted-foreground underline underline-offset-4 focus-ring outline-none hover:text-foreground"
                                    >
                                        Forgot your password?
                                    </Link>
                                )
                            }
                        />

                        <div className="flex items-center gap-3">
                            <Checkbox id="remember" name="remember" />
                            <Label htmlFor="remember">Remember me</Label>
                        </div>

                        <Button
                            type="submit"
                            className="h-10 w-full"
                            disabled={processing}
                            data-test="login-button"
                        >
                            {processing && <Spinner />}
                            Log in
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
