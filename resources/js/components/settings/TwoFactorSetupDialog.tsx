import type { Page } from '@inertiajs/core';
import type { RefObject } from 'react';
import { useEffect, useRef, useState } from 'react';

import { AuthForm } from '@/components/common/AuthForm';
import { Banner } from '@/components/common/Banner';
import { CopyField } from '@/components/common/CopyButton';
import { ErrorState } from '@/components/common/ErrorState';
import { Field } from '@/components/common/Field';
import { SaveFailureBanner } from '@/components/common/SaveFailureBanner';
import {
    flashedRecoveryCodes,
    RecoveryCodesStep,
} from '@/components/settings/RecoveryCodes';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Skeleton } from '@/components/ui/skeleton';
import { useBackCloses } from '@/hooks/use-back-closes';
import { useSaveFailure } from '@/hooks/use-request-failure';
import { useSecretRequest } from '@/hooks/use-secret-request';
import { requestJson, SecretMissing } from '@/lib/two-factor-requests';
import { confirm, qrCode, secretKey } from '@/routes/two-factor';

/** A plain-language guide to two-factor authentication. */
const GUIDE_URL =
    'https://ssd.eff.org/module/how-enable-two-factor-authentication';

type Setup = { svg: string; key: string };

/**
 * Loads the QR code and the setup key. A 404 or an empty answer means
 * that the server ended the setup, so it throws `SecretMissing`.
 */
async function loadSetup(): Promise<Setup> {
    const [qr, key] = await Promise.all([
        requestJson<{ svg?: string }>(qrCode()),
        requestJson<{ secretKey?: string }>(secretKey()),
    ]);

    if (!qr.svg || !key.secretKey) {
        throw new SecretMissing();
    }

    return { svg: qr.svg, key: key.secretKey };
}

type ScanStepProps = {
    nextLabel: string;
    onNext: () => void;
    onCancel: () => void;
    /** The server ended the setup, so the next start needs a new one. */
    onSetupEnded: () => void;
};

function ScanStep({
    nextLabel,
    onNext,
    onCancel,
    onSetupEnded,
}: ScanStepProps) {
    const setup = useSecretRequest(() =>
        loadSetup().catch((error: unknown) => {
            if (error instanceof SecretMissing) {
                onSetupEnded();
            }

            throw error;
        }),
    );

    return (
        <>
            <div className="flex flex-col gap-4 text-body sm:text-sm">
                <ol className="flex list-decimal flex-col gap-2 pl-5">
                    <li>
                        Install an authenticator app on your phone, for example
                        Google Authenticator, Microsoft Authenticator, 1Password
                        or Authy.
                    </li>
                    <li>In the app, add an account and scan this QR code.</li>
                </ol>
                {setup.missing ? (
                    <Banner variant="destructive" title="The setup ended.">
                        Close this window, then turn on two-factor
                        authentication again.
                    </Banner>
                ) : setup.failure ? (
                    <ErrorState
                        title="The setup key did not load."
                        description={setup.failure}
                        onRetry={setup.retry}
                    />
                ) : setup.data ? (
                    <>
                        {/* An img runs no script from the SVG. */}
                        <img
                            src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(setup.data.svg)}`}
                            alt="QR code for the authenticator app"
                            className="mx-auto size-48 rounded-lg"
                        />
                        <div className="flex flex-col gap-2">
                            <p>
                                If you cannot scan the code, type this setup key
                                in the app:
                            </p>
                            <CopyField
                                value={setup.data.key}
                                label="Copy the setup key"
                            />
                        </div>
                    </>
                ) : (
                    <Skeleton className="mx-auto size-48" />
                )}
                <p>
                    <a
                        href={GUIDE_URL}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="font-medium text-primary underline underline-offset-4 focus-ring outline-none"
                    >
                        Read a guide to two-factor authentication
                        <span className="sr-only"> (opens in a new tab)</span>
                    </a>
                </p>
            </div>
            <DialogFooter>
                <Button variant="outline" onClick={onCancel}>
                    Cancel
                </Button>
                <Button onClick={onNext} disabled={setup.data === null}>
                    {nextLabel}
                </Button>
            </DialogFooter>
        </>
    );
}

function CodeStep({
    onBack,
    onConfirmed,
}: {
    onBack: () => void;
    /** Gets the recovery codes from the flash of the confirm. */
    onConfirmed: (codes: string[] | null) => void;
}) {
    const { failure, clear, handlers } = useSaveFailure();
    const input = useRef<HTMLInputElement>(null);

    useEffect(() => input.current?.focus(), []);

    return (
        <AuthForm
            {...confirm.form()}
            errorBag="confirmTwoFactorAuthentication"
            resetOnError
            options={{ preserveScroll: true, preserveState: true }}
            onStart={clear}
            onSuccess={(page: Page) => onConfirmed(flashedRecoveryCodes(page))}
            {...handlers}
        >
            {({ errors, processing }) => (
                <>
                    <Field
                        ref={input}
                        name="code"
                        label="6-digit code"
                        hint="The app shows a new code every 30 seconds."
                        inputMode="numeric"
                        autoComplete="one-time-code"
                        required
                        error={errors.code}
                    />
                    <SaveFailureBanner
                        title="The code was not checked."
                        failure={failure}
                        processing={processing}
                    />
                    <DialogFooter>
                        <Button
                            type="button"
                            variant="outline"
                            onClick={onBack}
                            disabled={processing}
                        >
                            Back
                        </Button>
                        <Button type="submit" loading={processing}>
                            Confirm the code
                        </Button>
                    </DialogFooter>
                </>
            )}
        </AuthForm>
    );
}

type Step = 'scan' | 'code' | 'codes';

type TwoFactorSetupDialogProps = {
    open: boolean;
    requiresConfirmation: boolean;
    onClose: () => void;
    /**
     * The started setup is over: two-factor is on, or the server ended the
     * setup. The next start sends a new enable request.
     */
    onSetupDone: () => void;
    focusAfterClose: RefObject<HTMLElement | null>;
};

/**
 * The setup of two-factor authentication: scan the QR code, confirm a
 * code, then save the recovery codes from the flash of the confirm. The
 * setup key and the codes live only in the dialog, so they leave the DOM
 * when the dialog closes.
 */
export function TwoFactorSetupDialog({
    open,
    requiresConfirmation,
    onClose,
    onSetupDone,
    focusAfterClose,
}: TwoFactorSetupDialogProps) {
    const [step, setStep] = useState<Step>('scan');
    // The server sends the codes one time, in the flash of the confirm.
    const [codes, setCodes] = useState<string[] | null>(null);

    function close(): void {
        setStep('scan');
        setCodes(null);
        onClose();
    }

    function finish(flashed: string[] | null): void {
        onSetupDone();
        setCodes(flashed);
        setStep('codes');
    }

    useBackCloses(open, close);

    return (
        <Dialog open={open} onOpenChange={(next) => !next && close()}>
            <DialogContent
                className="max-h-[calc(100svh-2rem)] overflow-y-auto"
                onCloseAutoFocus={(event) => {
                    event.preventDefault();
                    focusAfterClose.current?.focus();
                }}
            >
                {step === 'codes' ? (
                    <RecoveryCodesStep
                        title="Save your recovery codes"
                        description="Two-factor authentication is on."
                        codes={codes}
                        onDone={close}
                    />
                ) : (
                    <>
                        <DialogHeader>
                            <DialogTitle>
                                Turn on two-factor authentication
                            </DialogTitle>
                            <DialogDescription>
                                {step === 'scan'
                                    ? 'Connect an authenticator app on your phone to your account.'
                                    : 'Enter the code that the app shows for rustybar.'}
                            </DialogDescription>
                        </DialogHeader>
                        {step === 'scan' ? (
                            <ScanStep
                                nextLabel={
                                    requiresConfirmation
                                        ? 'Enter the code'
                                        : 'Show the recovery codes'
                                }
                                onNext={() =>
                                    requiresConfirmation
                                        ? setStep('code')
                                        : finish(null)
                                }
                                onCancel={close}
                                onSetupEnded={onSetupDone}
                            />
                        ) : (
                            <CodeStep
                                onBack={() => setStep('scan')}
                                onConfirmed={finish}
                            />
                        )}
                    </>
                )}
            </DialogContent>
        </Dialog>
    );
}
