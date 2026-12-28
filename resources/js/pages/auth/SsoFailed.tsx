import { Head, Link } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { login } from '@/routes';

type SsoFailedProps = {
    /** What happened. */
    title: string;
    /** What to do. The log of the server has the detail. */
    message: string;
    /** Null when single sign-on is off now. */
    loginUrl?: string | null;
    /** True when the same account at the provider gets the same answer. */
    needsOtherAccount?: boolean;
    /** What to do when the provider shows the last account again. */
    accountHint?: string | null;
};

/** The end of a login with the identity provider that did not work. */
export default function SsoFailed({
    title,
    message,
    loginUrl = null,
    needsOtherAccount = false,
    accountHint = null,
}: SsoFailedProps) {
    return (
        <AuthLayout title={title}>
            <Head title={title} />

            <p className="text-center sm:text-sm">{message}</p>

            {loginUrl !== null && (
                <Button asChild className="h-10 w-full">
                    <a href={loginUrl}>
                        {needsOtherAccount
                            ? 'Log in with another account'
                            : 'Try again'}
                    </a>
                </Button>
            )}
            {accountHint !== null && (
                <p className="text-center text-sm text-muted-foreground">
                    {accountHint}
                </p>
            )}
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
