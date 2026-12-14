import { Form, Head, Link } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { logout } from '@/routes';
import { send } from '@/routes/verification';

type VerifyEmailProps = {
    status?: string;
};

// Fortify sends a key for this status, not a message.
const LINK_SENT = 'verification-link-sent';

export default function VerifyEmail({ status }: VerifyEmailProps) {
    return (
        <AuthLayout
            title="Verify your email address"
            description="Open the link in the email that rustybar sent to you. Then you can use rustybar."
            status={
                status === LINK_SENT
                    ? 'We sent a new verification link to your email address.'
                    : status
            }
        >
            <Head title="Verify your email address" />

            <Form {...send.form()} className="flex flex-col gap-3">
                {({ processing }) => (
                    <>
                        <Button
                            type="submit"
                            variant="secondary"
                            className="w-full"
                            loading={processing}
                        >
                            Resend the verification email
                        </Button>
                        <Link
                            href={logout()}
                            as="button"
                            className="mx-auto h-10 rounded-sm px-2 text-sm text-muted-foreground underline underline-offset-4 focus-ring outline-none hover:text-foreground"
                        >
                            Log out
                        </Link>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
