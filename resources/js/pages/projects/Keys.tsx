import { Head, Link } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { EmptyState } from '@/components/common/EmptyState';
import { OneTimeSecretBanner } from '@/components/common/OneTimeSecretBanner';
import { KeyForm } from '@/components/projects/keys/KeyForm';
import { KeyList } from '@/components/projects/keys/KeyList';
import { RotateKeyDialog } from '@/components/projects/keys/RotateKeyDialog';
import { SecretField } from '@/components/setup/SecretField';
import type { MutationOptions } from '@/hooks/use-mutation';
import { useMutation } from '@/hooks/use-mutation';
import AppLayout from '@/layouts/AppLayout';
import { keyPhrase } from '@/lib/key-names';
import { flashedServerKey } from '@/lib/server-key';
import { firstEvent } from '@/routes/projects';
import { index as issuesIndex } from '@/routes/projects/issues';
import { index as keysIndex, update } from '@/routes/projects/keys';
import type {
    KeyAction,
    ProjectKey,
    ProjectRef,
    ServerToken,
} from '@/types/projects';

type KeysProps = {
    project: ProjectRef;
    keys: ProjectKey[];
    mothtrap: { url: string };
    project_rate_limit: number | null;
    /** The limit when the key and the project have none. Null is no limit. */
    default_rate_limit: number | null;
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

export default function Keys({
    project,
    keys,
    mothtrap,
    project_rate_limit: projectRateLimit,
    default_rate_limit: defaultRateLimit,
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
        projectKey: null as ProjectKey | null,
    });
    const openForm = (projectKey: ProjectKey) =>
        setForm((current) => ({
            open: true,
            key: current.key + 1,
            projectKey,
        }));
    // A rotated server key, from a flash. It shows one time.
    const [serverToken, setServerToken] = useState<ServerToken | null>(null);

    const readServerToken: MutationOptions['onFlash'] = (flash) => {
        const token = flashedServerKey(flash, project.id);

        if (token) {
            setServerToken(token);
        }
    };

    const sortedKeys = [...keys].sort(serverFirst);

    const listProps = {
        projectRateLimit,
        defaultRateLimit,
        canManage: can.manage,
        onRotate: (key: ProjectKey) => setRotating({ open: true, key }),
        onEdit: (key: ProjectKey) => openForm(key),
        onToggle: (key: ProjectKey) =>
            run(
                busyKey('toggle', key),
                update({ project: project.id, key: key.id }),
                { data: { is_active: !key.is_active }, preserveState: true },
            ),
        busy: (action: KeyAction, key: ProjectKey) =>
            processing(busyKey(action, key)),
    };

    // The migrate command gives each project its Mothtrap keys.
    const noKeys = (
        <EmptyState
            variant="first-run"
            title="No keys."
            description="The Mothtrap SDKs cannot send events to this project. Run the migrate command of Mothtrap to add the keys."
        />
    );

    return (
        <AppLayout
            breadcrumbs={[
                { title: project.name, href: issuesIndex(project.id) },
                { title: 'Keys', href: keysIndex(project.id) },
            ]}
        >
            <Head title={`Keys - ${project.name}`} />

            <div className="flex max-w-3xl flex-col gap-6">
                <div className="flex flex-col gap-1">
                    <h1
                        ref={heading}
                        tabIndex={-1}
                        className="text-xl font-semibold outline-none"
                    >
                        Keys
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        A Mothtrap SDK needs the URL and a key. The server key
                        is a secret for the back end. The browser key is public
                        and goes into the front end. The{' '}
                        <Link
                            href={firstEvent(project.id)}
                            className="rounded-sm font-medium text-primary underline underline-offset-4 focus-ring"
                        >
                            setup guide
                        </Link>{' '}
                        has the steps for each SDK.
                    </p>
                    {!can.manage && (
                        <p className="text-muted-foreground sm:text-sm">
                            Only an owner or an admin can edit, rotate or
                            disable a key.
                        </p>
                    )}
                </div>

                <div className="flex min-w-0 flex-col gap-4">
                    <SecretField
                        label="Mothtrap URL"
                        hint="MOTHTRAP_URL"
                        value={mothtrap.url}
                    />

                    {serverToken && (
                        <OneTimeSecretBanner
                            title={`Copy your ${keyPhrase(serverToken.name)} now.`}
                            hint="To get a new value, rotate the key."
                            copyLabel="Copy the server key"
                            value={serverToken.value}
                            onDone={() => setServerToken(null)}
                            focusAfterDone={heading}
                        />
                    )}

                    {sortedKeys.length > 0 ? (
                        <KeyList keys={sortedKeys} {...listProps} />
                    ) : (
                        noKeys
                    )}
                </div>
            </div>

            {can.manage && form.projectKey && (
                <KeyForm
                    key={form.key}
                    open={form.open}
                    onOpenChange={(open) =>
                        setForm((current) => ({ ...current, open }))
                    }
                    projectId={project.id}
                    projectKey={form.projectKey}
                    projectRateLimit={projectRateLimit}
                    defaultRateLimit={defaultRateLimit}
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
