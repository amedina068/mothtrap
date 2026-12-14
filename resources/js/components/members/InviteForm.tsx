import { useForm } from '@inertiajs/react';
import { UserPlus } from 'lucide-react';
import type { FormEvent, RefObject } from 'react';
import { useState } from 'react';

import { Field } from '@/components/common/Field';
import { OneTimeSecretBanner } from '@/components/common/OneTimeSecretBanner';
import { SaveFailureBanner } from '@/components/common/SaveFailureBanner';
import { SelectField } from '@/components/common/SelectField';
import { Time } from '@/components/common/Time';
import { Button } from '@/components/ui/button';
import { NativeSelectOption } from '@/components/ui/native-select';
import { useSaveFailure } from '@/hooks/use-request-failure';
import { ROLE_DESCRIPTIONS, roleLabel } from '@/lib/members';
import { invite } from '@/routes/members';
import type { InvitationLink } from '@/types/members';

type InviteFormProps = {
    /** The roles that the user can give. */
    roles: string[];
    /** Gets the focus after Done removes the link, for example the page h1. */
    focusAfterDone: RefObject<HTMLElement | null>;
};

/**
 * Makes an invitation link. rustybar sends no email, so the admin copies
 * the link and sends it. The link comes in the flash of the response, one
 * time, and never in the page props. A new submit removes the old link
 * first, so the user cannot send the old link by mistake.
 */
export function InviteForm({ roles, focusAfterDone }: InviteFormProps) {
    const form = useForm({ email: '', role: 'member' });
    const [link, setLink] = useState<InvitationLink | null>(null);
    const { failure, clear, handlers } = useSaveFailure();

    function submit(event: FormEvent): void {
        event.preventDefault();
        clear();
        setLink(null);
        form.submit(invite(), {
            preserveScroll: true,
            preserveState: true,
            onFlash: (flash) => {
                const invitation = (flash as Record<string, unknown>)
                    .invitation as InvitationLink | undefined;

                if (invitation) {
                    setLink(invitation);
                }
            },
            onSuccess: () => form.reset('email'),
            ...handlers,
        });
    }

    return (
        <section
            aria-labelledby="invite-heading"
            className="flex flex-col gap-4"
        >
            <h2 id="invite-heading" className="font-medium text-foreground">
                Invite a person
            </h2>
            <form
                aria-labelledby="invite-heading"
                noValidate
                onSubmit={submit}
                className="grid gap-4 sm:grid-cols-[minmax(0,1fr)_12rem_auto] sm:items-start"
            >
                <Field
                    name="email"
                    id="invite-email"
                    label="Email address"
                    type="email"
                    required
                    autoComplete="off"
                    placeholder="dev@example.com"
                    value={form.data.email}
                    onChange={(event) =>
                        form.setData('email', event.target.value)
                    }
                    error={form.errors.email}
                />
                <SelectField
                    name="role"
                    id="invite-role"
                    label="Role"
                    value={form.data.role}
                    onChange={(event) =>
                        form.setData('role', event.target.value)
                    }
                    hint={ROLE_DESCRIPTIONS[form.data.role]}
                    error={form.errors.role}
                >
                    {roles.map((role) => (
                        <NativeSelectOption key={role} value={role}>
                            {roleLabel(role)}
                        </NativeSelectOption>
                    ))}
                </SelectField>
                {/* The top margin puts the button on the row of the inputs. */}
                <Button
                    type="submit"
                    loading={form.processing}
                    className="sm:mt-5.5"
                >
                    <UserPlus aria-hidden />
                    Make a link
                </Button>
                <div className="empty:hidden sm:col-span-3">
                    <SaveFailureBanner
                        title="The link was not made."
                        failure={failure}
                        processing={form.processing}
                    />
                </div>
            </form>
            {link && (
                <OneTimeSecretBanner
                    title={`Send this link to ${link.email}.`}
                    hint={
                        <>
                            The link works one time and expires{' '}
                            <Time value={link.expires_at} />. To get a new link,
                            make a new invitation.
                        </>
                    }
                    copyLabel="Copy the invitation link"
                    value={link.url}
                    onDone={() => setLink(null)}
                    focusAfterDone={focusAfterDone}
                />
            )}
        </section>
    );
}
