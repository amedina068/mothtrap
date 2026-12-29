import { Form, Head, Link, useForm, usePage } from '@inertiajs/react';
import { Check, X } from 'lucide-react';

import { Banner } from '@/components/common/Banner';
import { Field } from '@/components/common/Field';
import { FormErrorAlert } from '@/components/common/FormErrorAlert';
import { SelectField } from '@/components/common/SelectField';
import { Time } from '@/components/common/Time';
import { Section } from '@/components/projects/settings/Section';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { NativeSelectOption } from '@/components/ui/native-select';
import SettingsLayout from '@/layouts/SettingsLayout';
import { ABILITY_HELP, expiryLabel } from '@/lib/api-tokens';
import { destroy, show, update } from '@/routes/device';
import { index as tokensIndex } from '@/routes/tokens';

/** A pending device login. The props never hold the device code. */
type Authorization = {
    user_code: string;
    client_name: string;
    abilities: string[];
    expires_at: string;
};

/** The `device_login` flash after an approve or a deny. */
type DeviceLoginResult = {
    result: 'approved' | 'denied';
    client_name: string;
};

type DeviceProps = {
    /** The code of the URL or the form, or null. */
    code: string | null;
    /** The pending login of the code, or null. */
    authorization: Authorization | null;
    /** Why the server refused the code, or null. */
    error: string | null;
    /** The expiry choices, for example "90d" or "never". */
    expiries: string[];
    defaultExpiry: string;
};

function ResultBanner({ result }: { result: DeviceLoginResult }) {
    if (result.result === 'approved') {
        return (
            <Banner
                variant="success"
                title={`You approved the login of ${result.client_name}.`}
            >
                Go back to the terminal. The CLI gets its token at the next
                poll. The token shows on the{' '}
                <Link
                    href={tokensIndex()}
                    className="rounded-sm underline focus-ring"
                >
                    API tokens
                </Link>{' '}
                page, where you can revoke it.
            </Banner>
        );
    }

    return (
        <Banner title={`You denied the login of ${result.client_name}.`}>
            The terminal gets no token.
        </Banner>
    );
}

function CodeForm({
    code,
    error,
}: {
    code: string | null;
    error: string | null;
}) {
    return (
        <Form {...show.form()} className="flex flex-col gap-6">
            {({ processing }) => (
                <>
                    <Field
                        name="code"
                        id="device-code"
                        label="Code"
                        hint="The terminal shows the code, for example BCDF-GHJK."
                        required
                        maxLength={32}
                        autoComplete="off"
                        autoCapitalize="characters"
                        spellCheck={false}
                        className="font-mono uppercase"
                        defaultValue={code ?? ''}
                        error={error ?? undefined}
                    />
                    <div>
                        <Button type="submit" loading={processing}>
                            Check the code
                        </Button>
                    </div>
                </>
            )}
        </Form>
    );
}

function ApprovalForm({
    authorization,
    expiries,
    defaultExpiry,
}: {
    authorization: Authorization;
    expiries: string[];
    defaultExpiry: string;
}) {
    const form = useForm({
        user_code: authorization.user_code,
        expiry: defaultExpiry,
    });
    const errors = form.errors as Record<string, string | undefined>;

    return (
        <form
            noValidate
            className="flex flex-col gap-6"
            onSubmit={(event) => {
                event.preventDefault();
                form.submit(update(), { preserveScroll: true });
            }}
        >
            <FormErrorAlert errors={form.errors} />
            <Banner variant="warning" title="Compare the codes.">
                Approve only when this code is the code in your terminal, and
                you started the login. If you did not, deny it.
            </Banner>
            <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-3 sm:text-sm">
                <dt className="text-muted-foreground">Code</dt>
                <dd className="font-mono text-base font-semibold tracking-widest">
                    {authorization.user_code}
                </dd>
                <dt className="text-muted-foreground">Client</dt>
                <dd className="break-all">{authorization.client_name}</dd>
                <dt className="text-muted-foreground">Abilities</dt>
                <dd>
                    <ul className="flex flex-col gap-1">
                        {authorization.abilities.map((ability) => (
                            <li
                                key={ability}
                                className="flex flex-wrap items-center gap-2"
                            >
                                <Badge variant="outline" className="font-mono">
                                    {ability}
                                </Badge>
                                <span className="text-muted-foreground">
                                    {ABILITY_HELP[ability]}
                                </span>
                            </li>
                        ))}
                    </ul>
                </dd>
                <dt className="text-muted-foreground">Request expires</dt>
                <dd>
                    <Time value={authorization.expires_at} format="local" />
                </dd>
            </dl>
            {errors.user_code && (
                <p className="text-sm text-destructive">{errors.user_code}</p>
            )}
            <SelectField
                name="expiry"
                id="device-expiry"
                label="Token expiry"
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
            <div className="flex flex-wrap gap-3">
                <Button type="submit" loading={form.processing}>
                    <Check aria-hidden />
                    Approve the login
                </Button>
                <Button
                    type="button"
                    variant="outline"
                    disabled={form.processing}
                    onClick={() =>
                        form.submit(destroy(), { preserveScroll: true })
                    }
                >
                    <X aria-hidden />
                    Deny the login
                </Button>
            </div>
        </form>
    );
}

/**
 * The approval page of the device login of the client CLI. The CLI shows a
 * code and this URL. The user checks the code, then approves or denies.
 * The CLI gets the token itself, so the page never shows a token.
 */
export default function Device({
    code,
    authorization,
    error,
    expiries,
    defaultExpiry,
}: DeviceProps) {
    const { flash } = usePage();
    const result = (flash as Record<string, unknown>).device_login as
        DeviceLoginResult | undefined;

    return (
        <SettingsLayout>
            <Head title="Device login" />

            <div className="flex flex-col gap-12">
                <div className="flex flex-col gap-1">
                    <h1
                        tabIndex={-1}
                        className="text-xl font-semibold outline-none"
                    >
                        Device login
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        The Mothtrap client CLI asks for an API token with{' '}
                        <code className="font-mono">mothtrap auth login</code>.
                        Approve the login to give it a token as you.
                    </p>
                </div>

                {result && <ResultBanner result={result} />}

                {authorization ? (
                    <Section
                        id="device-request-heading"
                        title="Check the request"
                        description="The token gets these abilities. It sees only the projects that you can see."
                    >
                        <ApprovalForm
                            key={authorization.user_code}
                            authorization={authorization}
                            expiries={expiries}
                            defaultExpiry={defaultExpiry}
                        />
                    </Section>
                ) : (
                    <Section
                        id="device-code-heading"
                        title="Enter the code"
                        description="Type the code that the terminal shows."
                    >
                        <CodeForm key={code ?? ''} code={code} error={error} />
                    </Section>
                )}
            </div>
        </SettingsLayout>
    );
}
