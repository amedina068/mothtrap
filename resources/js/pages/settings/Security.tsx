import type { Page } from '@inertiajs/core';
import { Head } from '@inertiajs/react';
import { ShieldCheck, ShieldOff } from 'lucide-react';
import { useRef, useState } from 'react';

import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { Section } from '@/components/projects/settings/Section';
import { PasswordForm } from '@/components/settings/PasswordForm';
import {
    flashedRecoveryCodes,
    RecoveryCodesDialog,
} from '@/components/settings/RecoveryCodes';
import { TwoFactorSetupDialog } from '@/components/settings/TwoFactorSetupDialog';
import { Button } from '@/components/ui/button';
import { useMutation } from '@/hooks/use-mutation';
import SettingsLayout from '@/layouts/SettingsLayout';
import { disable, enable, regenerateRecoveryCodes } from '@/routes/two-factor';

type SecurityProps = {
    canManageTwoFactor: boolean;
    passwordRules: string;
    /** The same rules in words. Null when each password is good. */
    passwordHint?: string | null;
    twoFactorEnabled?: boolean;
    requiresConfirmation?: boolean;
    /** False when the user logs in only with single sign-on. */
    canUsePassword?: boolean;
};

type OpenDialog = 'setup' | 'disable' | 'regenerate' | 'codes' | null;

function TwoFactorSection({
    enabled,
    requiresConfirmation,
    canUsePassword,
}: {
    enabled: boolean;
    requiresConfirmation: boolean;
    canUsePassword: boolean;
}) {
    const { run, processing } = useMutation();
    const [dialog, setDialog] = useState<OpenDialog>(null);
    // The enable request made a setup key that is not confirmed yet. A new
    // page visit ends that setup on the server, and this state ends with it.
    const [setupStarted, setSetupStarted] = useState(false);
    // The new recovery codes from the flash of the regenerate request.
    const [newCodes, setNewCodes] = useState<string[] | null>(null);
    const heading = useRef<HTMLHeadingElement>(null);
    const close = () => {
        setDialog(null);
        setNewCodes(null);
    };

    function turnOn(): void {
        if (setupStarted) {
            setDialog('setup');

            return;
        }

        run('enable', enable(), {
            preserveState: true,
            onSuccess: (page: Page) => {
                // Another tab turned it on. Do not show that setup key.
                if (requiresConfirmation && page.props.twoFactorEnabled) {
                    return;
                }

                setSetupStarted(true);
                setDialog('setup');
            },
        });
    }

    const State = enabled ? ShieldCheck : ShieldOff;

    return (
        <section
            aria-labelledby="two-factor-heading"
            className="flex flex-col gap-6"
        >
            <div className="flex flex-col gap-1">
                <h2
                    ref={heading}
                    id="two-factor-heading"
                    tabIndex={-1}
                    className="text-base font-semibold outline-none"
                >
                    Two-factor authentication
                </h2>
                <p className="text-muted-foreground sm:text-sm">
                    {canUsePassword
                        ? 'With two-factor authentication, the login asks for your password and for a 6-digit code from an app on your phone. Then a stolen password alone cannot open your account.'
                        : 'With two-factor authentication, Mothtrap asks for a 6-digit code from an app on your phone after single sign-on.'}
                </p>
            </div>

            <p
                role="status"
                className={`flex items-center gap-2 font-medium sm:text-sm ${enabled ? 'text-success' : 'text-foreground'}`}
            >
                <State aria-hidden className="size-4 shrink-0" />
                {enabled
                    ? 'Two-factor authentication is on.'
                    : 'Two-factor authentication is off.'}
            </p>

            {enabled ? (
                <div className="flex flex-wrap gap-3">
                    <Button
                        variant="outline"
                        onClick={() => setDialog('regenerate')}
                    >
                        Make new recovery codes
                    </Button>
                    <Button
                        variant="outline"
                        onClick={() => setDialog('disable')}
                    >
                        Turn off two-factor authentication
                    </Button>
                </div>
            ) : (
                <div>
                    <Button loading={processing('enable')} onClick={turnOn}>
                        Turn on two-factor authentication
                    </Button>
                </div>
            )}

            <TwoFactorSetupDialog
                open={dialog === 'setup'}
                requiresConfirmation={requiresConfirmation}
                onClose={close}
                onSetupDone={() => setSetupStarted(false)}
                focusAfterClose={heading}
            />
            <ConfirmDialog
                open={dialog === 'disable'}
                onOpenChange={(open) => !open && close()}
                title="Turn off two-factor authentication?"
                description={`The login then asks for ${canUsePassword ? 'your password' : 'single sign-on'} only. Your recovery codes stop working.`}
                confirmLabel="Turn off two-factor authentication"
                processing={processing('disable')}
                fallbackFocus={heading}
                onConfirm={() =>
                    run('disable', disable(), {
                        preserveState: true,
                        onSuccess: close,
                    })
                }
            />
            <ConfirmDialog
                open={dialog === 'regenerate'}
                onOpenChange={(open) => !open && close()}
                title="Make new recovery codes?"
                description="The old recovery codes stop working now. The new codes show one time."
                confirmLabel="Make new recovery codes"
                destructive={false}
                processing={processing('regenerate')}
                onConfirm={() =>
                    run('regenerate', regenerateRecoveryCodes(), {
                        preserveState: true,
                        onSuccess: (page: Page) => {
                            setNewCodes(flashedRecoveryCodes(page));
                            setDialog('codes');
                        },
                    })
                }
            />
            <RecoveryCodesDialog
                open={dialog === 'codes'}
                codes={newCodes}
                onClose={close}
                focusAfterClose={heading}
            />
        </section>
    );
}

export default function Security({
    canManageTwoFactor,
    passwordRules,
    passwordHint,
    twoFactorEnabled = false,
    requiresConfirmation = false,
    canUsePassword = true,
}: SecurityProps) {
    return (
        <SettingsLayout>
            <Head title="Security" />

            <div className="flex flex-col gap-12">
                <div className="flex flex-col gap-1">
                    <h1 className="text-xl font-semibold">Security</h1>
                    <p className="text-muted-foreground sm:text-sm">
                        {canUsePassword
                            ? 'Change your password and protect the login with a code from your phone.'
                            : 'Protect the login with a code from your phone.'}
                    </p>
                </div>

                <Section
                    id="password-heading"
                    title="Password"
                    description={
                        canUsePassword
                            ? 'Use a long password that you do not use on other sites.'
                            : 'You log in with single sign-on. Mothtrap accepts no password for your account.'
                    }
                >
                    {canUsePassword && (
                        <PasswordForm
                            passwordRules={passwordRules}
                            passwordHint={passwordHint}
                        />
                    )}
                </Section>

                {canManageTwoFactor && (
                    <TwoFactorSection
                        enabled={twoFactorEnabled}
                        requiresConfirmation={requiresConfirmation}
                        canUsePassword={canUsePassword}
                    />
                )}
            </div>
        </SettingsLayout>
    );
}
