import { Head, Link, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { AuthForm } from '@/components/common/AuthForm';
import { Banner } from '@/components/common/Banner';
import { Field } from '@/components/common/Field';
import { Section } from '@/components/projects/settings/Section';
import { DeleteAccountDialog } from '@/components/settings/DeleteAccountDialog';
import { Button } from '@/components/ui/button';
import SettingsLayout from '@/layouts/SettingsLayout';
import { update } from '@/routes/profile';
import { send } from '@/routes/verification';

type ProfileProps = {
    /** The email address is not verified. */
    mustVerifyEmail: boolean;
    status?: string | null;
    /** True when a page confirms the user, in place of the password fields here. */
    confirmsOnPage?: boolean;
    /** False when single sign-on is on and the user is not an instance owner. */
    canChangeEmail?: boolean;
};

/** The status that the server flashes after it sends a verification link. */
const LINK_SENT = 'verification-link-sent';

type SharedUser = { name: string; email: string };

export default function Profile({
    mustVerifyEmail,
    status,
    confirmsOnPage = false,
    canChangeEmail = true,
}: ProfileProps) {
    const user = (usePage().props.auth as { user: SharedUser }).user;
    const [email, setEmail] = useState(user.email);
    // The server stores the email in lowercase, so the case is no change.
    const isNewEmail = email.toLowerCase() !== user.email.toLowerCase();

    return (
        <SettingsLayout>
            <Head title="Profile settings" />

            <div className="flex flex-col gap-12">
                <div className="flex flex-col gap-1">
                    <h1 className="text-xl font-semibold">Profile settings</h1>
                    <p className="text-muted-foreground sm:text-sm">
                        {canChangeEmail
                            ? 'Change your name and your email address.'
                            : 'Change your name.'}
                    </p>
                </div>

                <Section id="profile-heading" title="Profile">
                    <AuthForm
                        {...update.form()}
                        options={{ preserveScroll: true }}
                    >
                        {({ errors, processing }) => (
                            <>
                                <Field
                                    name="name"
                                    label="Name"
                                    defaultValue={user.name}
                                    autoComplete="name"
                                    required
                                    error={errors.name}
                                />
                                {canChangeEmail ? (
                                    <Field
                                        name="email"
                                        label="Email address"
                                        type="email"
                                        value={email}
                                        onChange={(event) =>
                                            setEmail(event.target.value)
                                        }
                                        autoComplete="username"
                                        required
                                        hint={
                                            confirmsOnPage && isNewEmail
                                                ? 'Mothtrap can ask you to confirm that it is you.'
                                                : undefined
                                        }
                                        error={errors.email}
                                    />
                                ) : (
                                    <FixedEmail
                                        email={user.email}
                                        error={errors.email}
                                    />
                                )}
                                {!confirmsOnPage &&
                                    (isNewEmail || errors.password) && (
                                        <Field
                                            name="password"
                                            label="Current password"
                                            type="password"
                                            autoComplete="current-password"
                                            hint="A new email address needs your password."
                                            error={errors.password}
                                        />
                                    )}
                                <div>
                                    <Button type="submit" loading={processing}>
                                        Save the profile
                                    </Button>
                                </div>
                            </>
                        )}
                    </AuthForm>

                    {mustVerifyEmail && (
                        <Banner title="Your email address is not verified.">
                            <p>
                                Open the link in the email that Mothtrap sent
                                you.{' '}
                                <Link
                                    href={send()}
                                    as="button"
                                    className="font-medium text-primary underline underline-offset-4 focus-ring outline-none"
                                >
                                    Send the verification email again
                                </Link>
                            </p>
                            {status === LINK_SENT && (
                                <p className="mt-2 font-medium">
                                    Mothtrap sent a new verification link to
                                    your email address.
                                </p>
                            )}
                        </Banner>
                    )}
                </Section>

                <Section
                    id="delete-account-heading"
                    title="Delete account"
                    description="Delete your account and leave each organization."
                >
                    <DeleteAccountDialog needsPassword={!confirmsOnPage} />
                </Section>
            </div>
        </SettingsLayout>
    );
}

/** The email as text. The login with single sign-on depends on it. */
function FixedEmail({ email, error }: { email: string; error?: string }) {
    return (
        <div className="flex flex-col gap-1">
            <p className="font-medium sm:text-sm">Email address</p>
            <p className="break-words">{email}</p>
            <p className="text-sm text-muted-foreground">
                You log in with single sign-on, so you cannot change the email
                address here. If it is not correct, ask the person who installed
                Mothtrap.
            </p>
            {error && (
                <p role="alert" className="text-sm text-destructive">
                    {error}
                </p>
            )}
            <input type="hidden" name="email" value={email} />
        </div>
    );
}
