import { Head, Link, usePage } from '@inertiajs/react';

import { AuthForm } from '@/components/common/AuthForm';
import { Field } from '@/components/common/Field';
import { PasswordField } from '@/components/common/PasswordField';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { roleLabel } from '@/lib/members';
import { login, logout } from '@/routes';

type AcceptInvitationProps = {
    /** Null when the link expired, was used or was revoked. */
    invitation: {
        email: string;
        role: string;
        organization: string;
        expires_at: string;
    } | null;
    /**
     * new: make an account. login: an account with the email exists, so log
     * in first. join: the signed-in user is the invited person. other:
     * another user is signed in. sso: a guest must use single sign-on.
     */
    mode?: 'new' | 'login' | 'join' | 'other' | 'sso';
    /** The rule of a new password for a password manager. */
    passwordRules?: string;
    /** The same rule in words. Null when each password is good. */
    passwordHint?: string | null;
};

/**
 * The invitation link. The props hold no token: the form posts to the URL
 * of the page, which holds the token.
 */
export default function AcceptInvitation({
    invitation,
    mode,
    passwordRules,
    passwordHint,
}: AcceptInvitationProps) {
    const url = usePage().url;

    return (
        <AuthLayout
            title="Join an organization"
            description="Mothtrap has no public sign-up. An admin sends the link."
        >
            <Head title="Join an organization" />

            {invitation === null ? (
                <div className="flex flex-col gap-2 text-center">
                    <p className="font-medium text-foreground">
                        This invitation link does not work.
                    </p>
                    <p className="text-muted-foreground sm:text-sm">
                        It expired, an admin revoked it, or somebody used it.
                        Ask an admin of the organization for a new link.
                    </p>
                </div>
            ) : (
                <>
                    <p className="text-center sm:text-sm">
                        Join{' '}
                        <span className="font-medium">
                            {invitation.organization}
                        </span>{' '}
                        as{' '}
                        <span className="font-medium">
                            {roleLabel(invitation.role).toLowerCase()}
                        </span>{' '}
                        with{' '}
                        <span className="font-medium break-all">
                            {invitation.email}
                        </span>
                        .
                    </p>

                    {(mode === 'new' || mode === 'join') && (
                        <AuthForm action={url} method="post">
                            {({ errors, processing }) => (
                                <>
                                    {/*
                                     * A link that another tab used comes
                                     * back as a token error. FormErrorAlert
                                     * reads it, but only to a screen reader.
                                     * This copy is for the eye.
                                     */}
                                    {errors.token && (
                                        <p className="text-sm text-destructive">
                                            {errors.token}
                                        </p>
                                    )}
                                    {mode === 'new' && (
                                        <>
                                            <Field
                                                name="name"
                                                label="Your name"
                                                type="text"
                                                required
                                                autoComplete="name"
                                                error={errors.name}
                                            />
                                            <PasswordField
                                                name="password"
                                                label="Password"
                                                required
                                                autoComplete="new-password"
                                                hint={passwordHint}
                                                error={errors.password}
                                                {...{
                                                    passwordrules:
                                                        passwordRules,
                                                }}
                                            />
                                        </>
                                    )}
                                    <Button
                                        type="submit"
                                        className="w-full"
                                        loading={processing}
                                    >
                                        {mode === 'new'
                                            ? 'Make the account and join'
                                            : `Join ${invitation.organization}`}
                                    </Button>
                                </>
                            )}
                        </AuthForm>
                    )}

                    {mode === 'sso' && (
                        <AuthForm action={url} method="post">
                            {({ errors, processing }) => (
                                <>
                                    {errors.token && (
                                        <p className="text-sm text-destructive">
                                            {errors.token}
                                        </p>
                                    )}
                                    <p className="text-center text-muted-foreground sm:text-sm">
                                        At the identity provider, use the
                                        account with this email address.
                                    </p>
                                    <Button
                                        type="submit"
                                        className="w-full"
                                        loading={processing}
                                    >
                                        Log in with single sign-on
                                    </Button>
                                </>
                            )}
                        </AuthForm>
                    )}

                    {mode === 'login' && (
                        <div className="flex flex-col gap-3 text-center">
                            <p className="text-muted-foreground sm:text-sm">
                                An account with this email exists. Log in, then
                                open the link again.
                            </p>
                            <Button asChild className="w-full">
                                <Link href={login()}>Log in</Link>
                            </Button>
                        </div>
                    )}

                    {mode === 'other' && (
                        <div className="flex flex-col gap-3 text-center">
                            <p className="text-muted-foreground sm:text-sm">
                                You are logged in with another email address.
                                Log out, then open the link again.
                            </p>
                            <Button
                                asChild
                                variant="outline"
                                className="w-full"
                            >
                                <Link href={logout()} as="button">
                                    Log out
                                </Link>
                            </Button>
                        </div>
                    )}
                </>
            )}
        </AuthLayout>
    );
}
