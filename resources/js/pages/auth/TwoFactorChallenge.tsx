import { Head } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { AuthForm } from '@/components/common/AuthForm';
import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { store } from '@/routes/two-factor/login';

type Mode = 'code' | 'recovery';

const modes = {
    code: {
        description: 'Enter the 6-digit code from your authenticator app.',
        switchLabel: 'Use a recovery code',
    },
    recovery: {
        description:
            'Enter one of the recovery codes that you saved when you turned on two-factor authentication.',
        switchLabel: 'Use the code from the app',
    },
} as const;

export default function TwoFactorChallenge() {
    const [mode, setMode] = useState<Mode>('code');
    const field = useRef<HTMLInputElement>(null);
    const switched = useRef(false);

    // After a switch, the focus goes to the new field. The first render
    // keeps the focus where the browser put it.
    useEffect(() => {
        if (switched.current) {
            field.current?.focus();
        }
    }, [mode]);

    return (
        <AuthLayout
            title="Two-factor authentication"
            description={modes[mode].description}
        >
            <Head title="Two-factor authentication" />

            {/* A new form for each mode drops the errors of the other one. */}
            <AuthForm key={mode} {...store.form()} resetOnError>
                {({ errors, processing }) => (
                    <>
                        {mode === 'code' ? (
                            <Field
                                ref={field}
                                name="code"
                                label="6-digit code"
                                inputMode="numeric"
                                autoComplete="one-time-code"
                                required
                                error={errors.code}
                            />
                        ) : (
                            <Field
                                ref={field}
                                name="recovery_code"
                                label="Recovery code"
                                autoComplete="off"
                                spellCheck={false}
                                required
                                error={errors.recovery_code}
                            />
                        )}
                        <Button
                            type="submit"
                            className="w-full"
                            loading={processing}
                        >
                            Continue
                        </Button>
                        <Button
                            type="button"
                            variant="link"
                            className="self-center"
                            disabled={processing}
                            onClick={() => {
                                switched.current = true;
                                setMode(mode === 'code' ? 'recovery' : 'code');
                            }}
                        >
                            {modes[mode].switchLabel}
                        </Button>
                    </>
                )}
            </AuthForm>
        </AuthLayout>
    );
}
