import { useForm } from '@inertiajs/react';
import { useRef } from 'react';

import { Field, FieldShell } from '@/components/common/Field';
import { SaveFailureBanner } from '@/components/common/SaveFailureBanner';
import { SelectField } from '@/components/common/SelectField';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { NativeSelectOption } from '@/components/ui/native-select';
import { Textarea } from '@/components/ui/textarea';
import type { MutationOptions } from '@/hooks/use-mutation';
import { useSaveFailure } from '@/hooks/use-request-failure';
import { store, update } from '@/routes/projects/keys';
import type { ProjectKey } from '@/types/projects';

/** What the form does: add a key of a kind, or change a key. */
export type KeyFormTarget =
    | { mode: 'create'; kind: ProjectKey['kind'] }
    | { mode: 'edit'; key: ProjectKey };

type KeyFormProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    projectId: number;
    target: KeyFormTarget;
    /** The scopes of a Rollbar token, from the `scopes` prop. */
    scopes: string[];
    /** Reads a new server token from the flash of the create. */
    onFlash: MutationOptions['onFlash'];
};

const SCOPE_LABELS: Record<string, string> = {
    post_client_item: 'post_client_item (browser)',
    post_server_item: 'post_server_item (server)',
};

/**
 * The allowed origins of the text field: one origin on each line. A comma
 * also ends an origin. An empty list allows each origin.
 */
export function originList(text: string): string[] {
    return text
        .split(/[\n,]/)
        .map((origin) => origin.trim())
        .filter((origin) => origin !== '');
}

/** An empty limit is no limit. */
function limitValue(limit: string): number | null {
    return limit.trim() === '' ? null : Number(limit);
}

function title(target: KeyFormTarget): string {
    if (target.mode === 'edit') {
        return `Edit the key ${target.key.name}`;
    }

    return target.kind === 'sentry' ? 'Add a DSN key' : 'Add a Rollbar token';
}

/**
 * The form of a new key or of a changed key. A new key does not change
 * the other keys. An edit changes the name and the rate limit, never the
 * value. The server shows a new server token one time, in a flash.
 */
export function KeyForm({
    open,
    onOpenChange,
    projectId,
    target,
    scopes,
    onFlash,
}: KeyFormProps) {
    const editing = target.mode === 'edit' ? target.key : null;
    const kind = target.mode === 'edit' ? target.key.kind : target.kind;
    // Only a Mothtrap browser key can have allowed origins.
    const browserKey =
        editing?.kind === 'rustybar' && editing.scope === 'browser';
    const form = useForm({
        name:
            editing?.name ??
            (kind === 'sentry' ? 'Sentry key' : 'Browser token'),
        scope: scopes.includes('post_client_item')
            ? 'post_client_item'
            : (scopes[0] ?? ''),
        rate_limit_per_minute: editing?.rate_limit_per_minute?.toString() ?? '',
        allowed_origins: (editing?.allowed_origins ?? []).join('\n'),
    });
    const { failure, clear, handlers } = useSaveFailure();
    const returnFocus = useRef<Element | null>(null);
    const errors = form.errors as Record<string, string | undefined>;

    function save(): void {
        clear();
        form.transform(
            ({ name, scope, rate_limit_per_minute, allowed_origins }) =>
                editing
                    ? {
                          name,
                          rate_limit_per_minute: limitValue(
                              rate_limit_per_minute,
                          ),
                          ...(browserKey
                              ? { allowed_origins: originList(allowed_origins) }
                              : {}),
                      }
                    : {
                          name,
                          kind,
                          scope: kind === 'rollbar' ? scope : null,
                          rate_limit_per_minute: limitValue(
                              rate_limit_per_minute,
                          ),
                      },
        );
        form.submit(
            editing
                ? update({ project: projectId, key: editing.id })
                : store(projectId),
            {
                preserveScroll: true,
                preserveState: true,
                onFlash,
                onSuccess: () => onOpenChange(false),
                ...handlers,
            },
        );
    }

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent
                className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-md"
                onOpenAutoFocus={() => {
                    returnFocus.current = document.activeElement;
                }}
                onCloseAutoFocus={(event) => {
                    event.preventDefault();

                    if (returnFocus.current instanceof HTMLElement) {
                        returnFocus.current.focus();
                    }
                }}
            >
                <DialogHeader>
                    <DialogTitle className="break-all">
                        {title(target)}
                    </DialogTitle>
                    <DialogDescription>
                        {editing
                            ? 'The value of the key does not change, so the SDKs keep working.'
                            : 'A new key does not change the existing keys.'}
                    </DialogDescription>
                </DialogHeader>
                <form
                    noValidate
                    className="flex flex-col gap-6"
                    onSubmit={(event) => {
                        event.preventDefault();
                        save();
                    }}
                >
                    <SaveFailureBanner
                        title="The key was not saved."
                        failure={failure}
                        processing={form.processing}
                    />
                    <Field
                        name="name"
                        id="key-name"
                        label="Name"
                        required
                        maxLength={100}
                        value={form.data.name}
                        error={errors.name}
                        onChange={(event) =>
                            form.setData('name', event.target.value)
                        }
                    />
                    {!editing && kind === 'rollbar' && (
                        <SelectField
                            name="scope"
                            id="key-scope"
                            label="Scope"
                            hint="Use post_client_item for a browser. Use post_server_item for a server. Mothtrap shows a new server token one time."
                            value={form.data.scope}
                            error={errors.scope}
                            onChange={(event) =>
                                form.setData('scope', event.target.value)
                            }
                        >
                            {scopes.map((scope) => (
                                <NativeSelectOption key={scope} value={scope}>
                                    {SCOPE_LABELS[scope] ?? scope}
                                </NativeSelectOption>
                            ))}
                        </SelectField>
                    )}
                    <Field
                        name="rate_limit_per_minute"
                        id="key-limit"
                        label="Rate limit (events each minute)"
                        hint="Leave it empty for no limit on the key. The limit of the project still applies."
                        type="number"
                        inputMode="numeric"
                        min={1}
                        max={1000000}
                        placeholder="No limit"
                        value={form.data.rate_limit_per_minute}
                        error={errors.rate_limit_per_minute}
                        onChange={(event) =>
                            form.setData(
                                'rate_limit_per_minute',
                                event.target.value,
                            )
                        }
                    />
                    {browserKey && (
                        <FieldShell
                            id="key-origins"
                            label="Allowed origins"
                            hint={
                                <>
                                    Write one origin on each line, for example{' '}
                                    <code>https://shop.example.com</code> or{' '}
                                    <code>https://*.example.com</code> for each
                                    subdomain. Use https. Only localhost and
                                    127.0.0.1 can use http. Leave it empty to
                                    accept events from each website. At most 20
                                    origins.
                                </>
                            }
                            error={errors.allowed_origins}
                        >
                            {(control) => (
                                <Textarea
                                    {...control}
                                    name="allowed_origins"
                                    rows={4}
                                    spellCheck={false}
                                    autoCapitalize="off"
                                    autoCorrect="off"
                                    placeholder="https://shop.example.com"
                                    className="font-mono"
                                    value={form.data.allowed_origins}
                                    onChange={(event) =>
                                        form.setData(
                                            'allowed_origins',
                                            event.target.value,
                                        )
                                    }
                                />
                            )}
                        </FieldShell>
                    )}
                    <DialogFooter>
                        <Button
                            type="button"
                            variant="outline"
                            disabled={form.processing}
                            onClick={() => onOpenChange(false)}
                        >
                            Cancel
                        </Button>
                        <Button type="submit" loading={form.processing}>
                            {editing ? 'Save the key' : 'Create the key'}
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
