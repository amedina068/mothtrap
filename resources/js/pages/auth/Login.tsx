import { Head, Link, usePage } from '@inertiajs/react';

import { AuthForm } from '@/components/common/AuthForm';
import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';
import AuthLayout from '@/layouts/AuthLayout';
import { login } from '@/routes';
import { store } from '@/routes/login';
import { request } from '@/routes/password';

type LoginProps = {
    status?: string;
    canResetPassword: boolean;
    /** The start of the login with the identity provider. Null when it is off. */
    ssoUrl?: string | null;
};

const linkClass =
    'rounded-sm text-foreground underline underline-offset-4 focus-ring outline-none';

/** The query that opens the password form when single sign-on is on. */
const PASSWORD_FORM = { query: { password: 1 } };

export default function Login({
    status,
    canResetPassword,
    ssoUrl = null,
}: LoginProps) {
    const { url, props } = usePage<{ errors?: { email?: string } }>();
    const showsPassword = ssoUrl === null || url.includes('password=1');

    if (!showsPassword) {
        return (
            <AuthLayout title="Log in" status={status}>
                <Head title="Log in" />

                {/* For example, a login link of the CLI that expired. */}
                {props.errors?.email && (
                    <p role="alert" className="text-sm text-destructive">
                        {props.errors.email}
                    </p>
                )}
                <Button asChild className="h-10 w-full">
                    {/* The provider is another site, so this is no Inertia visit. */}
                    <a href={ssoUrl} data-test="sso-button">
                        Log in with single sign-on
                    </a>
                </Button>
                <p className="text-center text-sm text-muted-foreground">
                    Only the instance owner can use a password.{' '}
                    <Link href={login(PASSWORD_FORM)} className={linkClass}>
                        Use a password
                    </Link>
                </p>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout
            title="Log in"
            description={
                ssoUrl === null
                    ? undefined
                    : 'Only the instance owner can use a password.'
            }
            status={status}
        >
            <Head title="Log in" />

            <AuthForm {...store.form()} resetOnSuccess={['password']}>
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
                            loading={processing}
                            data-test="login-button"
                        >
                            Log in
                        </Button>
                    </>
                )}
            </AuthForm>

            {ssoUrl !== null && (
                <p className="text-center text-sm text-muted-foreground">
                    Or,{' '}
                    <a href={ssoUrl} className={linkClass}>
                        log in with single sign-on
                    </a>
                </p>
            )}
        </AuthLayout>
    );
}
