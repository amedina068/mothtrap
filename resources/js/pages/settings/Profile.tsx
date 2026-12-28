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
};

/** The status that the server flashes after it sends a verification link. */
const LINK_SENT = 'verification-link-sent';

type SharedUser = { name: string; email: string };

export default function Profile({
    mustVerifyEmail,
    status,
    confirmsOnPage = false,
}: ProfileProps) {
    const user = (usePage().props.auth as { user: SharedUser }).user;
    const [email, setEmail] = useState(user.email);

    return (
        <SettingsLayout>
            <Head title="Profile settings" />

            <div className="flex flex-col gap-12">
                <div className="flex flex-col gap-1">
                    <h1 className="text-xl font-semibold">Profile settings</h1>
                    <p className="text-muted-foreground sm:text-sm">
                        Change your name and your email address.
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
                                        confirmsOnPage && email !== user.email
                                            ? 'Mothtrap can ask you to confirm that it is you.'
                                            : undefined
                                    }
                                    error={errors.email}
                                />
                                {!confirmsOnPage &&
                                    (email !== user.email ||
                                        errors.password) && (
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
