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
export function PasswordForm() {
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
                        required
                        error={errors.password}
                    />
                    <Field
                        name="password_confirmation"
                        label="Confirm the new password"
                        type="password"
                        autoComplete="new-password"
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
