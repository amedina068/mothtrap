import { Eye, Pencil, RefreshCw } from 'lucide-react';

import { Banner } from '@/components/common/Banner';
import { CopyField } from '@/components/common/CopyButton';
import { Time } from '@/components/common/Time';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { formatTime } from '@/lib/format';
import type { KeyAction, ProjectKey } from '@/types/projects';

/** QA-mobile-2: each key button is 44 px high on a touch screen. */
const KEY_BUTTON_CLASS = 'pointer-coarse:h-11';

type KeyListProps = {
    keys: ProjectKey[];
    /** The heading level of each key name. The default is 3. */
    headingLevel?: 3 | 4;
    canManage: boolean;
    onRotate: (key: ProjectKey) => void;
    onEdit: (key: ProjectKey) => void;
    onToggle: (key: ProjectKey) => void;
    onReveal: (key: ProjectKey) => void;
    /** True while the request of this action of this key runs. */
    busy: (action: KeyAction, key: ProjectKey) => boolean;
};

function KeyValue({
    projectKey,
    canManage,
    onReveal,
    busy,
}: {
    projectKey: ProjectKey;
} & Pick<KeyListProps, 'canManage' | 'onReveal' | 'busy'>) {
    if (projectKey.dsn) {
        return (
            <CopyField
                value={projectKey.dsn}
                label={`Copy the DSN of ${projectKey.name}`}
                muted={!projectKey.is_active}
            />
        );
    }

    if (!projectKey.masked) {
        const noun = projectKey.kind === 'rustybar' ? 'key' : 'token';

        return (
            <CopyField
                value={projectKey.public_key}
                label={`Copy the ${noun} ${projectKey.name}`}
                muted={!projectKey.is_active}
            />
        );
    }

    // A Mothtrap server key: the database holds only its digest, so the
    // props hold its hint, and nobody can see the key again.
    if (projectKey.kind === 'rustybar') {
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

    // A Rollbar server token: the props hold a masked value only.
    return (
        <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
            <div className="flex min-w-0 flex-col gap-1">
                <code className="truncate font-mono text-[0.8125rem] text-muted-foreground">
                    {projectKey.public_key}
                </code>
                <p className="text-sm text-muted-foreground">
                    {canManage
                        ? 'Reveal shows the full server token one time. Mothtrap asks for your password first.'
                        : 'Only an owner or an admin can see this server token.'}
                </p>
            </div>
            {canManage && (
                <Button
                    size="sm"
                    variant="outline"
                    className={KEY_BUTTON_CLASS}
                    loading={busy('reveal', projectKey)}
                    onClick={() => onReveal(projectKey)}
                >
                    <Eye aria-hidden />
                    Reveal <span className="sr-only">{projectKey.name}</span>
                </Button>
            )}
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
 * from each website, so the row warns.
 */
function AllowedOrigins({
    projectKey,
    origins,
}: {
    projectKey: ProjectKey;
    origins: string[];
}) {
    if (origins.length === 0) {
        return (
            <Banner
                variant="warning"
                role="status"
                title="This browser key accepts events from each website."
            >
                To accept events only from your own site, edit the key and add
                its origins.
            </Banner>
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
                            variant="outline"
                            className="font-mono break-all"
                        >
                            {origin}
                        </Badge>
                    </li>
                ))}
            </ul>
        </div>
    );
}

function KeyName({ level, children }: { level: 3 | 4; children: string }) {
    const Heading = level === 3 ? 'h3' : 'h4';

    return (
        <Heading className="text-base font-semibold break-all">
            {children}
        </Heading>
    );
}

export function KeyList({
    keys,
    headingLevel = 3,
    canManage,
    onRotate,
    onEdit,
    onToggle,
    onReveal,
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
                                <KeyName level={headingLevel}>
                                    {key.name}
                                </KeyName>
                                {key.scope && (
                                    <Badge
                                        variant="outline"
                                        className="font-mono"
                                    >
                                        {key.scope}
                                    </Badge>
                                )}
                                <Badge
                                    variant={
                                        key.is_active ? 'success' : 'secondary'
                                    }
                                >
                                    {key.is_active ? 'Active' : 'Disabled'}
                                </Badge>
                            </div>
                            <p className="text-sm text-muted-foreground">
                                {key.rate_limit_per_minute
                                    ? `Limit: ${key.rate_limit_per_minute} events a minute.`
                                    : 'No rate limit.'}{' '}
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
                        />
                    )}
                    <KeyValue
                        projectKey={key}
                        canManage={canManage}
                        onReveal={onReveal}
                        busy={busy}
                    />
                </li>
            ))}
        </ul>
    );
}
