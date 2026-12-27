import { Pencil, RefreshCw } from 'lucide-react';

import { Banner } from '@/components/common/Banner';
import { CopyField } from '@/components/common/CopyButton';
import { Time } from '@/components/common/Time';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { formatNumber, formatTime } from '@/lib/format';
import { keyPhrase } from '@/lib/key-names';
import type { KeyAction, ProjectKey } from '@/types/projects';

/** QA-mobile-2: each key button is 44 px high on a touch screen. */
const KEY_BUTTON_CLASS = 'pointer-coarse:h-11';

type KeyListProps = {
    keys: ProjectKey[];
    canManage: boolean;
    /** The limit of the project in events each minute, or null. */
    projectRateLimit: number | null;
    /** The limit when the key and the project have none. Null is no limit. */
    defaultRateLimit: number | null;
    onRotate: (key: ProjectKey) => void;
    onEdit: (key: ProjectKey) => void;
    onToggle: (key: ProjectKey) => void;
    /** True while the request of this action of this key runs. */
    busy: (action: KeyAction, key: ProjectKey) => boolean;
};

function KeyValue({
    projectKey,
    canManage,
}: {
    projectKey: ProjectKey;
} & Pick<KeyListProps, 'canManage'>) {
    if (!projectKey.masked) {
        return (
            <CopyField
                value={projectKey.public_key}
                label={`Copy the ${keyPhrase(projectKey.name)}`}
                muted={!projectKey.is_active}
            />
        );
    }

    // A server key: the database holds only its digest, so the props hold
    // its hint, and nobody can see the key again.
    return (
        <div className="flex min-w-0 flex-col gap-1">
            <code className="truncate font-mono text-[0.8125rem] text-muted-foreground">
                {projectKey.public_key}
            </code>
            <p className="text-sm text-muted-foreground">
                {canManage
                    ? 'Mothtrap shows a server key one time, when it is new. Rotate this key to see a new value.'
                    : 'Mothtrap shows a server key one time, when it is new. Only an owner or an admin can rotate it.'}
            </p>
        </div>
    );
}

/**
 * The warning of a server key that a browser page sent. Each visitor of that
 * page can copy the key, so the key must get a new value.
 */
function BrowserUseWarning({ usedAt }: { usedAt: string }) {
    return (
        <Banner
            variant="warning"
            role="status"
            title={`This server key was used from a browser at ${formatTime(usedAt, 'local')}.`}
        >
            Rotate it, and use the browser key in the front end.
        </Banner>
    );
}

/**
 * The allowed origins of a browser key. With no list, the key accepts events
 * from each website. A browser key is public, so this is not a fault.
 */
function AllowedOrigins({
    projectKey,
    origins,
    onChange,
}: {
    projectKey: ProjectKey;
    origins: string[];
    /** Opens the edit form. Undefined for a member. */
    onChange?: () => void;
}) {
    if (origins.length === 0) {
        return (
            <p className="text-sm text-muted-foreground">
                Allowed origins: any.
                {onChange && (
                    <>
                        {' '}
                        <button
                            type="button"
                            onClick={onChange}
                            className="relative rounded-sm font-medium text-primary underline underline-offset-4 focus-ring pointer-coarse:after:absolute pointer-coarse:after:-inset-3"
                        >
                            Change{' '}
                            <span className="sr-only">
                                the allowed origins of the{' '}
                                {keyPhrase(projectKey.name)}
                            </span>
                        </button>
                    </>
                )}
            </p>
        );
    }

    return (
        <div className="flex min-w-0 flex-col gap-1">
            <p className="text-sm text-muted-foreground">
                Accepts events only from these origins:
            </p>
            <ul
                aria-label={`Allowed origins of ${projectKey.name}`}
                className="flex flex-wrap gap-2"
            >
                {origins.map((origin) => (
                    <li key={origin}>
                        <Badge
                            variant="secondary"
                            className="font-mono break-all text-foreground"
                        >
                            {origin}
                        </Badge>
                    </li>
                ))}
            </ul>
        </div>
    );
}

/** The scope shows only when the name does not already say it. */
function showsScope({ scope, name }: ProjectKey): boolean {
    return Boolean(scope) && !name.toLowerCase().includes(scope ?? '');
}

/**
 * The limit of a key. With no limit of its own, the limit of the project
 * applies, or the default of the server when the project has none.
 */
function limitText(
    own: number | null,
    project: number | null,
    byDefault: number | null,
): string {
    if (own !== null) {
        return `Limit: ${formatNumber(own)} events a minute.`;
    }

    if (project !== null) {
        return `Limit of the project: ${formatNumber(project)} events a minute.`;
    }

    return byDefault === null
        ? 'No rate limit.'
        : `Default limit of the project: ${formatNumber(byDefault)} events a minute.`;
}

export function KeyList({
    keys,
    canManage,
    projectRateLimit,
    defaultRateLimit,
    onRotate,
    onEdit,
    onToggle,
    busy,
}: KeyListProps) {
    return (
        <ul className="flex flex-col gap-4">
            {keys.map((key) => (
                <li
                    key={key.id}
                    className="flex min-w-0 flex-col gap-4 rounded-xl bg-card p-5 text-card-foreground shadow-sm ring-1 ring-edge"
                >
                    <div className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
                        <div className="flex min-w-0 flex-col gap-1">
                            <div className="flex flex-wrap items-center gap-2">
                                <h2 className="text-base font-semibold break-all">
                                    {key.name}
                                </h2>
                                {showsScope(key) && (
                                    <Badge
                                        variant="secondary"
                                        className="font-mono text-foreground"
                                    >
                                        {key.scope}
                                    </Badge>
                                )}
                                <Badge
                                    variant={
                                        key.is_active ? 'success' : 'secondary'
                                    }
                                    className="inset-ring-0"
                                >
                                    {key.is_active ? 'Active' : 'Disabled'}
                                </Badge>
                            </div>
                            <p className="text-sm text-muted-foreground">
                                {limitText(
                                    key.rate_limit_per_minute,
                                    projectRateLimit,
                                    defaultRateLimit,
                                )}{' '}
                                Last used{' '}
                                <Time
                                    value={key.last_used_at}
                                    fallback="never"
                                />
                                .
                            </p>
                        </div>
                        {canManage && (
                            <div className="flex shrink-0 flex-wrap gap-2">
                                <Button
                                    size="sm"
                                    variant="ghost"
                                    className={KEY_BUTTON_CLASS}
                                    onClick={() => onEdit(key)}
                                >
                                    <Pencil aria-hidden />
                                    Edit{' '}
                                    <span className="sr-only">{key.name}</span>
                                </Button>
                                <Button
                                    size="sm"
                                    variant="outline"
                                    className={KEY_BUTTON_CLASS}
                                    onClick={() => onRotate(key)}
                                >
                                    <RefreshCw aria-hidden />
                                    Rotate{' '}
                                    <span className="sr-only">{key.name}</span>
                                </Button>
                                <Button
                                    size="sm"
                                    variant="ghost"
                                    className={KEY_BUTTON_CLASS}
                                    loading={busy('toggle', key)}
                                    onClick={() => onToggle(key)}
                                >
                                    {key.is_active ? 'Disable' : 'Enable'}{' '}
                                    <span className="sr-only">{key.name}</span>
                                </Button>
                            </div>
                        )}
                    </div>
                    {key.browser_used_at && (
                        <BrowserUseWarning usedAt={key.browser_used_at} />
                    )}
                    {key.allowed_origins && (
                        <AllowedOrigins
                            projectKey={key}
                            origins={key.allowed_origins}
                            onChange={canManage ? () => onEdit(key) : undefined}
                        />
                    )}
                    <KeyValue projectKey={key} canManage={canManage} />
                </li>
            ))}
        </ul>
    );
}
