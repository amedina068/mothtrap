import { Head, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { AuthForm } from '@/components/common/AuthForm';
import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { store } from '@/routes/password/confirm';
import { confirm } from '@/routes/sso';

type ConfirmPasswordProps = {
    /** True when a button sent the person here. The action did not run. */
    interrupted?: boolean;
    /** The path of the page to open after the confirmation. */
    returnTo?: string | null;
    /** False when the user logs in only with single sign-on. */
    canUsePassword?: boolean;
    /** True when single sign-on is on. */
    canUseSso?: boolean;
};

const CLICK_AGAIN = 'Then fill in the form or click the button again.';

/** The first sentence of the page: what the person does here. */
function instruction(canUsePassword: boolean, canUseSso: boolean): string {
    if (!canUsePassword) {
        return 'Log in again with single sign-on to continue.';
    }

    return canUseSso
        ? 'Enter your password or log in again with single sign-on to continue.'
        : 'Enter your password to continue.';
}

export default function ConfirmPassword({
    interrupted = false,
    returnTo = null,
    canUsePassword = true,
    canUseSso = false,
}: ConfirmPasswordProps) {
    const title = canUsePassword
        ? 'Confirm your password'
        : 'Confirm that it is you';
    const text = instruction(canUsePassword, canUseSso);
    const after = <AfterConfirmation {...{ returnTo, interrupted }} />;

    return (
        <AuthLayout
            title={title}
            description={interrupted ? `${text} ${CLICK_AGAIN}` : text}
        >
            <Head title={title} />

            {canUsePassword && (
                <AuthForm {...store.form()} resetOnSuccess>
                    {({ errors, processing }) => (
                        <>
                            {after}
                            <Field
                                name="password"
                                label="Password"
                                type="password"
                                required
                                autoComplete="current-password"
                                error={errors.password}
                            />
                            <Button
                                type="submit"
                                className="w-full"
                                loading={processing}
                            >
                                Confirm the password
                            </Button>
                        </>
                    )}
                </AuthForm>
            )}

            {canUseSso && (
                <SsoConfirmation primary={!canUsePassword}>
                    {after}
                </SsoConfirmation>
            )}
        </AuthLayout>
    );
}

/**
 * What the server does after the confirmation. The form carries it, because
 * another request of the page can change the session at the same time.
 */
function AfterConfirmation({
    returnTo,
    interrupted,
}: {
    returnTo: string | null;
    interrupted: boolean;
}) {
    return (
        <>
            {returnTo !== null && (
                <input type="hidden" name="return" value={returnTo} />
            )}
            {interrupted && (
                <input type="hidden" name="interrupted" value="1" />
            )}
        </>
    );
}

/** Sends the user to the identity provider, which asks for the login again. */
function SsoConfirmation({
    primary,
    children,
}: {
    primary: boolean;
    children: ReactNode;
}) {
    // The error comes with a page load, because the provider is another site.
    const { errors } = usePage<{ errors: { sso?: string } }>().props;

    return (
        <AuthForm {...confirm.form()}>
            {({ processing }) => (
                <>
                    {children}
                    {errors?.sso && (
                        <p role="alert" className="text-sm text-destructive">
                            {errors.sso}
                        </p>
                    )}
                    <Button
                        type="submit"
                        variant={primary ? 'default' : 'outline'}
                        className="w-full"
                        loading={processing}
                    >
                        Confirm with single sign-on
                    </Button>
                </>
            )}
        </AuthForm>
    );
}
