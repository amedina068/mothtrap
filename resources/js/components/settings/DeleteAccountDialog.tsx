import { useState } from 'react';

import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import { useMutation } from '@/hooks/use-mutation';
import { destroy } from '@/routes/profile';

/**
 * The "Delete my account" button and its confirm dialog. The server needs
 * the password. The last owner of an organization or of the server cannot
 * delete the account, and the server says why on the password field.
 */
export function DeleteAccountDialog() {
    const [open, setOpen] = useState(false);
    const [password, setPassword] = useState('');
    const [error, setError] = useState<string>();
    const { run, processing } = useMutation();

    function changeOpen(next: boolean): void {
        setOpen(next);

        if (!next) {
            setPassword('');
            setError(undefined);
        }
    }

    function confirm(): void {
        run('delete', destroy(), {
            data: { password },
            onError: (errors) => {
                setPassword('');
                setError(
                    errors.password ??
                        'The account was not deleted. Try again.',
                );
            },
        });
    }

    return (
        <>
            <div>
                <Button
                    variant="outline"
                    className="text-destructive"
                    onClick={() => setOpen(true)}
                >
                    Delete my account
                </Button>
            </div>
            <ConfirmDialog
                open={open}
                onOpenChange={changeOpen}
                title="Delete your account?"
                description="You lose access to each organization and project. You cannot undo this."
                confirmLabel="Delete my account"
                confirmDisabled={password === ''}
                processing={processing('delete')}
                onConfirm={confirm}
            >
                <form
                    noValidate
                    onSubmit={(event) => {
                        event.preventDefault();

                        if (password !== '') {
                            confirm();
                        }
                    }}
                >
                    <Field
                        name="password"
                        id="delete-account-password"
                        label="Password"
                        hint="Type your password to confirm."
                        type="password"
                        autoComplete="current-password"
                        value={password}
                        onChange={(event) => {
                            setPassword(event.target.value);
                            setError(undefined);
                        }}
                        error={error}
                    />
                </form>
            </ConfirmDialog>
        </>
    );
}
