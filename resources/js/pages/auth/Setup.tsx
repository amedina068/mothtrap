import { Form, Head } from '@inertiajs/react';
import type { ComponentProps } from 'react';

import { Banner } from '@/components/common/Banner';
import { CopyButton } from '@/components/common/CopyButton';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout from '@/layouts/AuthLayout';
import { show, store } from '@/routes/setup';

type SetupProps = {
    /** The valid setup token, or an empty string. */
    token: string;
    tokenIsValid: boolean;
    tokenWasWrong: boolean;
    setupUrlCommands: { label: string; command: string }[];
    defaults: { organization: string; project: string };
};

type FieldProps = ComponentProps<'input'> & {
    name: string;
    label: string;
    error?: string;
    hint?: string;
};

/** A labeled input. The hint and the error connect to the input. */
function Field({ name, label, error, hint, ...input }: FieldProps) {
    const hintId = hint ? `${name}-hint` : undefined;
    const errorId = error ? `${name}-error` : undefined;
    const describedBy = [hintId, errorId].filter(Boolean).join(' ');

    return (
        <div className="grid gap-2">
            <Label htmlFor={name}>{label}</Label>
            <Input
                id={name}
                name={name}
                aria-invalid={error ? true : undefined}
                aria-describedby={describedBy || undefined}
                {...input}
            />
            {hint && (
                <p id={hintId} className="text-sm text-muted-foreground">
                    {hint}
                </p>
            )}
            {error && (
                <p id={errorId} className="text-sm text-destructive">
                    {error}
                </p>
            )}
        </div>
    );
}

function FindSetupUrl({
    tokenWasWrong,
    setupUrlCommands,
}: Pick<SetupProps, 'tokenWasWrong' | 'setupUrlCommands'>) {
    return (
        <AuthLayout
            title="Find the setup URL"
            description="This instance has no account yet. The setup URL holds a token that proves that you operate this server."
        >
            {tokenWasWrong && (
                <Banner
                    variant="destructive"
                    title="The token in this URL is not correct."
                >
                    Copy the full setup URL again.
                </Banner>
            )}

            <div className="flex flex-col gap-3">
                <p className="text-muted-foreground sm:text-sm">
                    On the server, run the command for your install. The last
                    line of the output is the setup URL.
                </p>
                <ul className="flex flex-col gap-2">
                    {setupUrlCommands.map((item) => (
                        <li
                            key={item.command}
                            className="flex items-center gap-2 rounded-lg bg-muted py-1 pr-1 pl-3"
                        >
                            <div className="flex min-w-0 flex-1 flex-col">
                                <span className="text-xs text-muted-foreground">
                                    {item.label}
                                </span>
                                <code
                                    title={item.command}
                                    className="truncate font-mono text-[0.8125rem] text-foreground"
                                >
                                    {item.command}
                                </code>
                            </div>
                            <CopyButton
                                value={item.command}
                                label={`Copy the ${item.label} command`}
                            />
                        </li>
                    ))}
                </ul>
                <p className="text-sm text-muted-foreground">
                    If your container has another name, use that name. In a
                    container, put{' '}
                    <code className="font-mono text-[0.8125rem] text-foreground">
                        docker exec &lt;container&gt;
                    </code>{' '}
                    before the artisan command.
                </p>
            </div>

            <Form {...show.form()} className="flex flex-col gap-6">
                {({ processing }) => (
                    <>
                        <Field
                            name="token"
                            label="Setup token or setup URL"
                            type="text"
                            required
                            autoComplete="off"
                            spellCheck={false}
                            placeholder="http://localhost:8080/setup?token=..."
                            className="font-mono"
                        />
                        <Button
                            type="submit"
                            className="w-full"
                            loading={processing}
                        >
                            Continue
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}

export default function Setup({
    token,
    tokenIsValid,
    tokenWasWrong,
    setupUrlCommands,
    defaults,
}: SetupProps) {
    if (!tokenIsValid) {
        return (
            <>
                <Head title="Set up" />
                <FindSetupUrl
                    tokenWasWrong={tokenWasWrong}
                    setupUrlCommands={setupUrlCommands}
                />
            </>
        );
    }

    return (
        <AuthLayout
            title="Set up rustybar"
            description="Create the owner account, the organization and the first project of this instance."
        >
            <Head title="Set up" />

            {/* The token goes in the body of the POST, never in the URL. */}
            <Form
                {...store.form()}
                resetOnSuccess={['password', 'password_confirmation']}
                className="flex flex-col gap-8"
            >
                {({ errors, processing }) => (
                    <>
                        <input type="hidden" name="token" value={token} />
                        {errors.token && (
                            <Banner
                                variant="destructive"
                                title="The setup did not start."
                            >
                                {errors.token}
                            </Banner>
                        )}

                        <fieldset className="flex flex-col gap-6">
                            <legend className="mb-4 text-sm font-medium text-muted-foreground">
                                Owner account
                            </legend>
                            <Field
                                name="name"
                                label="Name"
                                type="text"
                                required
                                autoComplete="name"
                                error={errors.name}
                            />
                            <Field
                                name="email"
                                label="Email address"
                                type="email"
                                required
                                autoComplete="email"
                                placeholder="email@example.com"
                                error={errors.email}
                            />
                            <Field
                                name="password"
                                label="Password"
                                type="password"
                                required
                                autoComplete="new-password"
                                error={errors.password}
                            />
                            <Field
                                name="password_confirmation"
                                label="Confirm password"
                                type="password"
                                required
                                autoComplete="new-password"
                                error={errors.password_confirmation}
                            />
                        </fieldset>

                        <fieldset className="flex flex-col gap-6">
                            <legend className="mb-4 text-sm font-medium text-muted-foreground">
                                Workspace
                            </legend>
                            <Field
                                name="organization"
                                label="Organization"
                                type="text"
                                required
                                defaultValue={defaults.organization}
                                error={errors.organization}
                            />
                            <Field
                                name="project"
                                label="First project"
                                type="text"
                                required
                                defaultValue={defaults.project}
                                hint="A project receives the errors of one app. You can add more projects later."
                                error={errors.project}
                            />
                        </fieldset>

                        <div className="flex flex-col gap-3">
                            <Button
                                type="submit"
                                className="w-full"
                                loading={processing}
                            >
                                Create the instance
                            </Button>
                            <p className="text-center text-sm text-muted-foreground">
                                Next, rustybar shows the DSN of the project and
                                the SDK snippets.
                            </p>
                        </div>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
