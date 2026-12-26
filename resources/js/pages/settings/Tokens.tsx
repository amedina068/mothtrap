import { Head, Link, useForm } from '@inertiajs/react';
import { KeyRound, Trash2 } from 'lucide-react';
import { useRef, useState } from 'react';

import { CheckboxRow } from '@/components/common/CheckboxRow';
import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { Field } from '@/components/common/Field';
import { OneTimeSecretBanner } from '@/components/common/OneTimeSecretBanner';
import { SaveFailureBanner } from '@/components/common/SaveFailureBanner';
import { SelectField } from '@/components/common/SelectField';
import { Time } from '@/components/common/Time';
import { Section } from '@/components/projects/settings/Section';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { NativeSelectOption } from '@/components/ui/native-select';
import { useConfirmRemoval } from '@/hooks/use-confirm-removal';
import { useSaveFailure } from '@/hooks/use-request-failure';
import SettingsLayout from '@/layouts/SettingsLayout';
import { ABILITY_HELP, expiryLabel } from '@/lib/api-tokens';
import { index as agentsIndex } from '@/routes/agents';
import { destroy, store } from '@/routes/tokens';

/** One API token of the user. The props never hold its value. */
type TokenRow = {
    id: number;
    name: string;
    abilities: string[];
    created_at: string | null;
    last_used_at: string | null;
    expires_at: string | null;
    expired: boolean;
};

/** A new token from the `api_token` flash. It shows one time. */
type NewToken = { id: number; name: string; value: string };

type TokensProps = {
    tokens: TokenRow[];
    /** The product abilities, in the order of the server. */
    abilities: string[];
    /** The expiry choices, for example "90d" or "never". */
    expiries: string[];
    defaultExpiry: string;
    mothtrapUrl: string;
};

/** The abilities that a new form selects: the read abilities. */
function readAbilities(abilities: string[]): string[] {
    return abilities.filter((ability) => ability.endsWith(':read'));
}

function CreateTokenForm({
    abilities,
    expiries,
    defaultExpiry,
    onCreated,
}: Pick<TokensProps, 'abilities' | 'expiries' | 'defaultExpiry'> & {
    onCreated: (token: NewToken) => void;
}) {
    const form = useForm({
        name: '',
        abilities: readAbilities(abilities),
        expiry: defaultExpiry,
    });
    const { failure, clear, handlers } = useSaveFailure();
    const errors = form.errors as Record<string, string | undefined>;

    // The list keeps the order of the server.
    function toggle(ability: string, checked: boolean): void {
        form.setData(
            'abilities',
            abilities.filter((item) =>
                item === ability ? checked : form.data.abilities.includes(item),
            ),
        );
    }

    function save(): void {
        clear();
        form.submit(store(), {
            preserveScroll: true,
            preserveState: true,
            onFlash: (flash) => {
                const token = (flash as Record<string, unknown>).api_token as
                    NewToken | undefined;

                if (token) {
                    onCreated(token);
                }
            },
            onSuccess: () => form.reset(),
            ...handlers,
        });
    }

    return (
        <form
            noValidate
            className="flex flex-col gap-6"
            onSubmit={(event) => {
                event.preventDefault();
                save();
            }}
        >
            <SaveFailureBanner
                title="The token was not created."
                failure={failure}
                processing={form.processing}
            />
            <Field
                name="name"
                id="token-name"
                label="Name"
                hint="Name the place that uses the token, for example laptop or GitHub Actions."
                required
                maxLength={255}
                autoComplete="off"
                value={form.data.name}
                error={errors.name}
                onChange={(event) => form.setData('name', event.target.value)}
            />
            <fieldset
                className="flex min-w-0 flex-col gap-1"
                aria-describedby={
                    errors.abilities ? 'token-abilities-error' : undefined
                }
            >
                <legend className="mb-1 text-sm font-medium">Abilities</legend>
                {abilities.map((ability) => (
                    <CheckboxRow
                        key={ability}
                        id={`token-ability-${ability.replace(':', '-')}`}
                        checked={form.data.abilities.includes(ability)}
                        onChange={(checked) => toggle(ability, checked)}
                        label={
                            <>
                                <code className="font-mono">{ability}</code>
                                <span className="text-muted-foreground">
                                    {ABILITY_HELP[ability]}
                                </span>
                            </>
                        }
                    />
                ))}
                <p className="text-sm text-muted-foreground">
                    A write ability also gives its read ability.
                </p>
                {errors.abilities && (
                    <p
                        id="token-abilities-error"
                        className="text-sm text-destructive"
                    >
                        {errors.abilities}
                    </p>
                )}
            </fieldset>
            <SelectField
                name="expiry"
                id="token-expiry"
                label="Expiry"
                hint="After this time, the token stops working."
                value={form.data.expiry}
                error={errors.expiry}
                onChange={(event) => form.setData('expiry', event.target.value)}
            >
                {expiries.map((expiry) => (
                    <NativeSelectOption key={expiry} value={expiry}>
                        {expiryLabel(expiry)}
                    </NativeSelectOption>
                ))}
            </SelectField>
            <div>
                <Button type="submit" loading={form.processing}>
                    <KeyRound aria-hidden />
                    Create token
                </Button>
            </div>
        </form>
    );
}

function TokenList({
    tokens,
    onRevoke,
}: {
    tokens: TokenRow[];
    onRevoke: (token: TokenRow) => void;
}) {
    if (tokens.length === 0) {
        return (
            <p className="text-muted-foreground sm:text-sm">
                You have no API tokens.
            </p>
        );
    }

    return (
        <ul className="flex flex-col gap-4">
            {tokens.map((token) => (
                <li
                    key={token.id}
                    className="flex min-w-0 flex-col gap-3 rounded-xl bg-card p-5 text-card-foreground shadow-sm ring-1 ring-edge sm:flex-row sm:items-start sm:justify-between"
                >
                    <div className="flex min-w-0 flex-col gap-2">
                        <div className="flex flex-wrap items-center gap-2">
                            <h3 className="text-base font-semibold break-all">
                                {token.name}
                            </h3>
                            {token.expired && (
                                <Badge variant="secondary">Expired</Badge>
                            )}
                        </div>
                        <ul
                            aria-label={`Abilities of ${token.name}`}
                            className="flex flex-wrap gap-2"
                        >
                            {token.abilities.length === 0 ? (
                                <li>
                                    <Badge
                                        variant="secondary"
                                        className="text-foreground"
                                    >
                                        All product abilities
                                    </Badge>
                                </li>
                            ) : (
                                token.abilities.map((ability) => (
                                    <li key={ability}>
                                        <Badge
                                            variant="secondary"
                                            className="font-mono text-foreground"
                                        >
                                            {ability}
                                        </Badge>
                                    </li>
                                ))
                            )}
                        </ul>
                        <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-sm text-muted-foreground">
                            <dt>Created</dt>
                            <dd>
                                <Time value={token.created_at} />
                            </dd>
                            <dt>Last used</dt>
                            <dd>
                                <Time
                                    value={token.last_used_at}
                                    fallback="Never"
                                />
                            </dd>
                            <dt>Expires</dt>
                            <dd>
                                <Time
                                    value={token.expires_at}
                                    format="local"
                                    fallback="Never"
                                />
                            </dd>
                        </dl>
                    </div>
                    <div className="shrink-0">
                        <Button
                            size="sm"
                            variant="outline"
                            className="pointer-coarse:h-11"
                            onClick={() => onRevoke(token)}
                        >
                            <Trash2 aria-hidden />
                            Revoke token{' '}
                            <span className="sr-only">{token.name}</span>
                        </Button>
                    </div>
                </li>
            ))}
        </ul>
    );
}

/**
 * The API tokens of the user for the REST API, the MCP server and the
 * client CLI. The server shows a new token one time, in a flash. The
 * mutations keep the page state, so the banner and the focus stay.
 */
export default function Tokens({
    tokens,
    abilities,
    expiries,
    defaultExpiry,
    mothtrapUrl,
}: TokensProps) {
    const heading = useRef<HTMLHeadingElement>(null);
    const [newToken, setNewToken] = useState<NewToken | null>(null);
    const revocation = useConfirmRemoval((token: TokenRow) =>
        destroy(token.id),
    );

    return (
        <SettingsLayout>
            <Head title="API tokens" />

            <div className="flex flex-col gap-12">
                <div className="flex flex-col gap-1">
                    <h1
                        ref={heading}
                        tabIndex={-1}
                        className="text-xl font-semibold outline-none"
                    >
                        API tokens
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        An API token opens the REST API, the MCP server and the
                        client CLI as you. One token opens all the projects of
                        your organizations, and a new project appears with no
                        change.
                    </p>
                    <p className="text-muted-foreground sm:text-sm">
                        To connect Claude Code, Codex or Cursor, open{' '}
                        <Link
                            href={agentsIndex()}
                            className="rounded-sm font-medium text-primary underline underline-offset-4 focus-ring"
                        >
                            AI agents (MCP)
                        </Link>
                        .
                    </p>
                </div>

                {newToken && (
                    <OneTimeSecretBanner
                        title={`Copy the token ${newToken.name} now.`}
                        hint="If you lose it, revoke it and create a new token."
                        copyLabel="Copy the token"
                        value={newToken.value}
                        onDone={() => setNewToken(null)}
                        focusAfterDone={heading}
                    />
                )}

                <Section
                    id="tokens-heading"
                    title="Your tokens"
                    description="Revoke a token that you do not use. A revoked token stops working now."
                >
                    <TokenList tokens={tokens} onRevoke={revocation.ask} />
                </Section>

                <Section
                    id="create-token-heading"
                    title="Create a token"
                    description="Give the token only the abilities that it needs."
                >
                    <CreateTokenForm
                        abilities={abilities}
                        expiries={expiries}
                        defaultExpiry={defaultExpiry}
                        onCreated={setNewToken}
                    />
                </Section>

                <Section
                    id="use-token-heading"
                    title="Use a token with the CLI"
                    description="The Mothtrap client CLI runs on your computer. It reads the URL and the token from environment variables."
                >
                    <pre className="overflow-x-auto rounded-md bg-muted p-4 font-mono text-sm">
                        <code>
                            {`export MOTHTRAP_URL=${mothtrapUrl}\nexport MOTHTRAP_TOKEN='<token>'`}
                        </code>
                    </pre>
                    <p className="text-muted-foreground sm:text-sm">
                        Or run{' '}
                        <code className="font-mono">
                            mothtrap auth login --with-token
                        </code>
                        . The command reads the token from the standard input
                        and stores it. Other API clients send the token in the{' '}
                        <code className="font-mono">Authorization: Bearer</code>{' '}
                        header.
                    </p>
                </Section>
            </div>

            <ConfirmDialog
                title={`Revoke the token ${revocation.target?.name ?? ''}?`}
                description="Each client that uses this token stops working now. You cannot undo this."
                confirmLabel="Revoke token"
                {...revocation.dialog}
                fallbackFocus={heading}
            />
        </SettingsLayout>
    );
}
