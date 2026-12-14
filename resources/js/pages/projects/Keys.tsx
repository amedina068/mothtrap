import { Head } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { useRef, useState } from 'react';

import { Banner } from '@/components/common/Banner';
import { CopyField } from '@/components/common/CopyButton';
import { EmptyState } from '@/components/common/EmptyState';
import { KeyList } from '@/components/projects/keys/KeyList';
import { RotateKeyDialog } from '@/components/projects/keys/RotateKeyDialog';
import { SecretField } from '@/components/setup/SecretField';
import { Button } from '@/components/ui/button';
import type { MutationOptions } from '@/hooks/use-mutation';
import { useMutation } from '@/hooks/use-mutation';
import AppLayout from '@/layouts/AppLayout';
import { reveal, update } from '@/routes/projects/keys';
import type { ProjectKey, ProjectRef, ServerToken } from '@/types/projects';

type KeysProps = {
    project: ProjectRef;
    keys: ProjectKey[];
    rollbar: { endpoint: string; item_url: string };
    can: { manage: boolean };
};

function Section({
    id,
    title,
    description,
    children,
}: {
    id: string;
    title: string;
    description: ReactNode;
    children: ReactNode;
}) {
    return (
        <section aria-labelledby={id} className="flex min-w-0 flex-col gap-4">
            <div className="flex flex-col gap-1">
                <h2 id={id} className="text-base font-semibold text-foreground">
                    {title}
                </h2>
                <div className="flex flex-col gap-2 text-muted-foreground sm:text-sm">
                    {description}
                </div>
            </div>
            {children}
        </section>
    );
}

export default function Keys({ project, keys, rollbar, can }: KeysProps) {
    const heading = useRef<HTMLHeadingElement>(null);
    const { run, processing } = useMutation();
    const [rotating, setRotating] = useState({
        open: false,
        key: null as ProjectKey | null,
    });
    // A new or revealed server token, from a flash. It shows one time.
    const [serverToken, setServerToken] = useState<ServerToken | null>(null);

    const readServerToken: MutationOptions['onFlash'] = (flash) => {
        const token = (flash as Record<string, unknown>).server_token as
            ServerToken | undefined;

        if (token) {
            setServerToken(token);
        }
    };

    const sentryKeys = keys.filter((key) => key.kind === 'sentry');
    const rollbarKeys = keys.filter((key) => key.kind === 'rollbar');

    const listProps = {
        canManage: can.manage,
        onRotate: (key: ProjectKey) => setRotating({ open: true, key }),
        onToggle: (key: ProjectKey) =>
            run(
                `toggle-${key.id}`,
                update({ project: project.id, key: key.id }),
                { data: { is_active: !key.is_active }, preserveState: true },
            ),
        // The server asks for the password first, then flashes the token.
        onReveal: (key: ProjectKey) =>
            run(
                `reveal-${key.id}`,
                reveal({ project: project.id, key: key.id }),
                { preserveState: true, onFlash: readServerToken },
            ),
        busy: (action: 'toggle' | 'reveal', key: ProjectKey) =>
            processing(`${action}-${key.id}`),
    };

    const empty = (title: string) => (
        <EmptyState
            variant={can.manage ? 'first-run' : 'permission'}
            title={title}
            description={
                can.manage
                    ? 'The SDKs cannot send these events to this project.'
                    : 'Ask an owner or an admin of the organization to add a key.'
            }
        />
    );

    return (
        <AppLayout>
            <Head title={`Keys - ${project.name}`} />

            <div className="flex max-w-3xl flex-col gap-10">
                <div className="flex flex-col gap-1">
                    <h1
                        ref={heading}
                        tabIndex={-1}
                        className="text-xl font-semibold outline-none"
                    >
                        Client keys
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        The SDKs send events with these keys. A change reaches
                        the ingest within 5 seconds.
                    </p>
                    {!can.manage && (
                        <p className="text-muted-foreground sm:text-sm">
                            Only an owner or an admin can rotate or disable a
                            key.
                        </p>
                    )}
                </div>

                <Section
                    id="sentry-keys"
                    title="Sentry DSN"
                    description={
                        <p>
                            A DSN (Data Source Name) is the address that a
                            Sentry SDK sends events to. It holds the key of the
                            project. Set the dsn option of the SDK to this
                            value.
                        </p>
                    }
                >
                    {sentryKeys.length > 0 ? (
                        <KeyList keys={sentryKeys} {...listProps} />
                    ) : (
                        empty('No Sentry keys.')
                    )}
                </Section>

                <Section
                    id="rollbar-keys"
                    title="Rollbar access tokens"
                    description={
                        <>
                            <p>
                                Set the endpoint of the Rollbar SDK to a URL
                                below, and the access token to a token of this
                                project. The scope of a token says where it can
                                send from:
                            </p>
                            <dl className="grid gap-x-3 gap-y-1 sm:grid-cols-[auto_1fr]">
                                <dt className="font-mono text-[0.8125rem] text-foreground">
                                    post_server_item
                                </dt>
                                <dd>
                                    A server token for rollbar-php,
                                    rollbar-laravel and pyrollbar. Keep it
                                    secret. This page masks it.
                                </dd>
                                <dt className="font-mono text-[0.8125rem] text-foreground">
                                    post_client_item
                                </dt>
                                <dd>
                                    A browser token for rollbar.js. It is not
                                    secret, because each visitor of your site
                                    can read it.
                                </dd>
                            </dl>
                        </>
                    }
                >
                    <SecretField
                        label="Rollbar endpoint"
                        hint="rollbar-php, rollbar-laravel, pyrollbar"
                        value={rollbar.endpoint}
                    />
                    <SecretField
                        label="Rollbar item URL"
                        hint="rollbar.js"
                        value={rollbar.item_url}
                    />

                    {serverToken && (
                        <Banner
                            variant="success"
                            title={`Copy the server token ${serverToken.name} now.`}
                            action={
                                <Button
                                    variant="outline"
                                    size="sm"
                                    onClick={() => setServerToken(null)}
                                >
                                    Done
                                </Button>
                            }
                        >
                            <div className="flex flex-col gap-2">
                                <p>
                                    rustybar shows it one time. To get a new
                                    value, rotate the token.
                                </p>
                                <CopyField
                                    value={serverToken.value}
                                    label="Copy the server token"
                                />
                            </div>
                        </Banner>
                    )}

                    {rollbarKeys.length > 0 ? (
                        <KeyList keys={rollbarKeys} {...listProps} />
                    ) : (
                        empty('No Rollbar tokens.')
                    )}
                </Section>
            </div>

            {can.manage && (
                <RotateKeyDialog
                    open={rotating.open}
                    onOpenChange={(open) =>
                        setRotating((current) => ({ ...current, open }))
                    }
                    projectId={project.id}
                    projectKey={rotating.key}
                    onFlash={readServerToken}
                    fallbackFocus={heading}
                />
            )}
        </AppLayout>
    );
}
