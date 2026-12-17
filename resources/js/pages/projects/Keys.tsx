import { Head } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import type { ReactNode } from 'react';
import { useRef, useState } from 'react';

import { EmptyState } from '@/components/common/EmptyState';
import { OneTimeSecretBanner } from '@/components/common/OneTimeSecretBanner';
import type { KeyFormTarget } from '@/components/projects/keys/KeyForm';
import { KeyForm } from '@/components/projects/keys/KeyForm';
import { KeyList } from '@/components/projects/keys/KeyList';
import { RollbarScopeHelp } from '@/components/projects/keys/RollbarScopeHelp';
import { RotateKeyDialog } from '@/components/projects/keys/RotateKeyDialog';
import { SecretField } from '@/components/setup/SecretField';
import { Button } from '@/components/ui/button';
import type { MutationOptions } from '@/hooks/use-mutation';
import { useMutation } from '@/hooks/use-mutation';
import AppLayout from '@/layouts/AppLayout';
import { reveal, update } from '@/routes/projects/keys';
import type {
    KeyAction,
    ProjectKey,
    ProjectRef,
    ServerToken,
} from '@/types/projects';

type KeysProps = {
    project: ProjectRef;
    keys: ProjectKey[];
    rustybar: { url: string };
    rollbar: { endpoint: string; item_url: string };
    scopes: string[];
    can: { manage: boolean };
};

/** The `useMutation` key of one action of one project key. */
function busyKey(action: KeyAction, key: ProjectKey): string {
    return `${action}-${key.id}`;
}

/** The server key first, then the browser key, each oldest first. */
function serverFirst(left: ProjectKey, right: ProjectKey): number {
    const rank = (key: ProjectKey) => (key.scope === 'server' ? 0 : 1);

    return rank(left) - rank(right) || left.id - right.id;
}

function Section({
    id,
    title,
    description,
    action,
    level = 2,
    children,
}: {
    id: string;
    title: string;
    description: ReactNode;
    /** A button at the end of the title row, for example "Add a DSN key". */
    action?: ReactNode;
    /** The heading level of the title. A section inside a section is 3. */
    level?: 2 | 3;
    children: ReactNode;
}) {
    const Heading = level === 2 ? 'h2' : 'h3';

    return (
        <section aria-labelledby={id} className="flex min-w-0 flex-col gap-4">
            <div className="flex flex-col gap-1">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <Heading
                        id={id}
                        className="text-base font-semibold text-foreground"
                    >
                        {title}
                    </Heading>
                    {action}
                </div>
                <div className="flex flex-col gap-2 text-muted-foreground sm:text-sm">
                    {description}
                </div>
            </div>
            {children}
        </section>
    );
}

export default function Keys({
    project,
    keys,
    rustybar,
    rollbar,
    scopes,
    can,
}: KeysProps) {
    const heading = useRef<HTMLHeadingElement>(null);
    const { run, processing } = useMutation();
    const [rotating, setRotating] = useState({
        open: false,
        key: null as ProjectKey | null,
    });
    // A new key for each open gives the form fresh values.
    const [form, setForm] = useState({
        open: false,
        key: 0,
        target: { mode: 'create', kind: 'sentry' } as KeyFormTarget,
    });
    const openForm = (target: KeyFormTarget) =>
        setForm((current) => ({ open: true, key: current.key + 1, target }));
    // A new or revealed server token, from a flash. It shows one time.
    const [serverToken, setServerToken] = useState<ServerToken | null>(null);

    const readServerToken: MutationOptions['onFlash'] = (flash) => {
        const token = (flash as Record<string, unknown>).server_token as
            ServerToken | undefined;

        if (token) {
            setServerToken(token);
        }
    };

    const rustybarKeys = keys
        .filter((key) => key.kind === 'rustybar')
        .sort(serverFirst);
    const sentryKeys = keys.filter((key) => key.kind === 'sentry');
    const rollbarKeys = keys.filter((key) => key.kind === 'rollbar');
    // The flash names the key by id. A rustybar server key shows its banner
    // in the rustybar section, and a Rollbar server token in its section.
    const flashedKind = keys.find((key) => key.id === serverToken?.id)?.kind;

    const listProps = {
        canManage: can.manage,
        onRotate: (key: ProjectKey) => setRotating({ open: true, key }),
        onEdit: (key: ProjectKey) => openForm({ mode: 'edit', key }),
        onToggle: (key: ProjectKey) =>
            run(
                busyKey('toggle', key),
                update({ project: project.id, key: key.id }),
                { data: { is_active: !key.is_active }, preserveState: true },
            ),
        // The server asks for the password first, then flashes the token.
        onReveal: (key: ProjectKey) =>
            run(
                busyKey('reveal', key),
                reveal({ project: project.id, key: key.id }),
                { preserveState: true, onFlash: readServerToken },
            ),
        busy: (action: KeyAction, key: ProjectKey) =>
            processing(busyKey(action, key)),
    };

    const addButton = (kind: ProjectKey['kind'], label: string) =>
        can.manage && (
            <Button
                size="sm"
                variant="outline"
                className="pointer-coarse:h-11"
                onClick={() => openForm({ mode: 'create', kind })}
            >
                <Plus aria-hidden />
                {label}
            </Button>
        );

    const legacyEmpty = (text: string) => (
        <p className="text-muted-foreground sm:text-sm">{text}</p>
    );

    // The migrate command gives each project its rustybar keys.
    const noRustybarKeys = (
        <EmptyState
            variant="first-run"
            title="No rustybar keys."
            description="The rustybar SDKs cannot send events to this project. Run the migrate command of rustybar to add the keys."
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
                            Only an owner or an admin can add, edit, rotate or
                            disable a key.
                        </p>
                    )}
                </div>

                <Section
                    id="rustybar-keys"
                    title="rustybar keys"
                    description={
                        <p>
                            A rustybar SDK needs the URL and a key. The server
                            key is a secret for the back end. The browser key is
                            public and goes into the front end.
                        </p>
                    }
                >
                    <SecretField
                        label="rustybar URL"
                        hint="RUSTYBAR_URL"
                        value={rustybar.url}
                    />

                    {serverToken && flashedKind === 'rustybar' && (
                        <OneTimeSecretBanner
                            title={`Copy the server key ${serverToken.name} now.`}
                            hint="To get a new value, rotate the key."
                            copyLabel="Copy the server key"
                            value={serverToken.value}
                            onDone={() => setServerToken(null)}
                            focusAfterDone={heading}
                        />
                    )}

                    {rustybarKeys.length > 0 ? (
                        <KeyList keys={rustybarKeys} {...listProps} />
                    ) : (
                        noRustybarKeys
                    )}
                </Section>

                <Section
                    id="legacy-keys"
                    title="Legacy keys"
                    description={
                        <p>
                            The Sentry and Rollbar SDKs are deprecated. They
                            work until rustybar v1.0.0. Move each app to a
                            rustybar SDK. Then disable its legacy keys.
                        </p>
                    }
                >
                    <Section
                        id="sentry-keys"
                        level={3}
                        title="Sentry DSN"
                        action={addButton('sentry', 'Add a DSN key')}
                        description={
                            <p>
                                A DSN (Data Source Name) is the address that a
                                Sentry SDK sends events to. It holds the key of
                                the project. Set the dsn option of the SDK to
                                this value.
                            </p>
                        }
                    >
                        {sentryKeys.length > 0 ? (
                            <KeyList
                                keys={sentryKeys}
                                headingLevel={4}
                                {...listProps}
                            />
                        ) : (
                            legacyEmpty('This project has no Sentry keys.')
                        )}
                    </Section>

                    <Section
                        id="rollbar-keys"
                        level={3}
                        title="Rollbar access tokens"
                        action={addButton('rollbar', 'Add a Rollbar token')}
                        description={
                            <>
                                <p>
                                    Set the endpoint of the Rollbar SDK to a URL
                                    below, and the access token to a token of
                                    this project. The scope of a token says
                                    where it can send from:
                                </p>
                                <RollbarScopeHelp />
                            </>
                        }
                    >
                        <SecretField
                            label="Rollbar endpoint"
                            hint="rollbar-php, rollbar-laravel, pyrollbar (the SDK adds item/)"
                            value={rollbar.endpoint}
                        />
                        <SecretField
                            label="Rollbar item URL"
                            hint="rollbar.js"
                            value={rollbar.item_url}
                        />

                        {serverToken && flashedKind !== 'rustybar' && (
                            <OneTimeSecretBanner
                                title={`Copy the server token ${serverToken.name} now.`}
                                hint="To get a new value, rotate the token."
                                copyLabel="Copy the server token"
                                value={serverToken.value}
                                onDone={() => setServerToken(null)}
                                focusAfterDone={heading}
                            />
                        )}

                        {rollbarKeys.length > 0 ? (
                            <KeyList
                                keys={rollbarKeys}
                                headingLevel={4}
                                {...listProps}
                            />
                        ) : (
                            legacyEmpty('This project has no Rollbar tokens.')
                        )}
                    </Section>
                </Section>
            </div>

            {can.manage && (
                <KeyForm
                    key={form.key}
                    open={form.open}
                    onOpenChange={(open) =>
                        setForm((current) => ({ ...current, open }))
                    }
                    projectId={project.id}
                    target={form.target}
                    scopes={scopes}
                    onFlash={readServerToken}
                />
            )}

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
