import { Form, Head } from '@inertiajs/react';

import { Banner } from '@/components/common/Banner';
import { CopyButton } from '@/components/common/CopyButton';
import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';
import { show, store } from '@/routes/setup';

type SetupProps = {
    /** True when the session holds the correct setup token. */
    tokenIsValid: boolean;
    tokenWasWrong: boolean;
    setupUrlCommands: { label: string; command: string }[];
    defaults: { organization: string; project: string };
};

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
                    before the Mothtrap command.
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
            title="Set up Mothtrap"
            description="Create the owner account, the organization and the first project of this instance."
        >
            <Head title="Set up" />

            {/* The server reads the setup token from the session. */}
            <Form
                {...store.form()}
                resetOnSuccess={['password', 'password_confirmation']}
                className="flex flex-col gap-8"
            >
                {({ errors, processing }) => (
                    <>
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
                                Next, Mothtrap shows the keys of the project and
                                the SDK snippets.
                            </p>
                        </div>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
