import { AuthForm } from '@/components/common/AuthForm';
import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import { update } from '@/routes/user-password';

const PASSWORD_FIELDS = [
    'current_password',
    'password',
    'password_confirmation',
];

/** Changes the password of the signed-in user. The server flashes a toast. */
export function PasswordForm({
    passwordRules,
    passwordHint,
}: {
    /** The rules for a password manager, in the `passwordrules` format. */
    passwordRules: string;
    /** The same rules in words. Null when each password is good. */
    passwordHint?: string | null;
}) {
    // React has no type for this attribute. It renders it as is.
    const rules = { passwordrules: passwordRules };

    return (
        <AuthForm
            {...update.form()}
            options={{ preserveScroll: true }}
            resetOnSuccess
            resetOnError={PASSWORD_FIELDS}
        >
            {({ errors, processing }) => (
                <>
                    <Field
                        name="current_password"
                        label="Current password"
                        type="password"
                        autoComplete="current-password"
                        required
                        error={errors.current_password}
                    />
                    <Field
                        name="password"
                        label="New password"
                        type="password"
                        autoComplete="new-password"
                        {...rules}
                        required
                        hint={passwordHint}
                        error={errors.password}
                    />
                    <Field
                        name="password_confirmation"
                        label="Confirm the new password"
                        type="password"
                        autoComplete="new-password"
                        {...rules}
                        required
                        error={errors.password_confirmation}
                    />
                    <div>
                        <Button
                            type="submit"
                            variant="secondary"
                            loading={processing}
                        >
                            Change the password
                        </Button>
                    </div>
                </>
            )}
        </AuthForm>
    );
}
