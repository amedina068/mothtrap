import { Head, Link } from '@inertiajs/react';

import { AuthForm } from '@/components/common/AuthForm';
import { Field } from '@/components/common/Field';
import { CodeBlock } from '@/components/setup/CodeBlock';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { login } from '@/routes';
import { email } from '@/routes/password';

type ForgotPasswordProps = {
    status?: string;
    /** The command that makes a reset link, when the server sends no email. */
    command?: string | null;
    /** True when single sign-on is on. The answer is the same for each email. */
    ownerOnly?: boolean;
};

function description(command: boolean, ownerOnly: boolean): string {
    if (command) {
        const text =
            'This server cannot send email. Run this command on the server to get a reset link.';

        return ownerOnly
            ? `Only the instance owner can use a password. ${text}`
            : text;
    }

    return ownerOnly
        ? 'Only the instance owner can use a password. If you are the instance owner, enter your email address to get a reset link.'
        : 'Enter your email address. Mothtrap sends you a link to reset your password.';
}

export default function ForgotPassword({
    status,
    command,
    ownerOnly = false,
}: ForgotPasswordProps) {
    return (
        <AuthLayout
            title="Forgot password"
            description={description(Boolean(command), ownerOnly)}
            status={status}
        >
            <Head title="Forgot password" />

            {command ? (
                <div className="flex flex-col gap-2">
                    <CodeBlock
                        code={command}
                        language="shell"
                        label="Command for a reset link"
                        copyLabel="Copy the command"
                        className="[&_pre]:break-words [&_pre]:whitespace-pre-wrap"
                    />
                    <p className="text-sm text-muted-foreground">
                        Use your own email address. If you cannot open the
                        server, ask the person who installed Mothtrap.
                    </p>
                </div>
            ) : (
                <AuthForm {...email.form()}>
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
                            <Button
                                type="submit"
                                className="w-full"
                                loading={processing}
                            >
                                Send the reset link
                            </Button>
                        </>
                    )}
                </AuthForm>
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
