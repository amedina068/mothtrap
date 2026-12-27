import { useForm } from '@inertiajs/react';
import { useRef } from 'react';

import { Field, FieldShell } from '@/components/common/Field';
import { SaveFailureBanner } from '@/components/common/SaveFailureBanner';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Textarea } from '@/components/ui/textarea';
import type { MutationOptions } from '@/hooks/use-mutation';
import { useSaveFailure } from '@/hooks/use-request-failure';
import { formatNumber } from '@/lib/format';
import { keyPhrase } from '@/lib/key-names';
import { update } from '@/routes/projects/keys';
import type { ProjectKey } from '@/types/projects';

type KeyFormProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    projectId: number;
    /** The key that the form changes. */
    projectKey: ProjectKey;
    projectRateLimit: number | null;
    defaultRateLimit: number | null;
    /** Reads a server key from the flash of the save. */
    onFlash: MutationOptions['onFlash'];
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

/** An empty limit is no limit of the key itself. */
function limitValue(limit: string): number | null {
    return limit.trim() === '' ? null : Number(limit);
}

/**
 * Which limit applies to the key. The limit of the project always applies.
 * The default applies only when the key and the project have no limit.
 */
function limitHelp(
    project: number | null,
    byDefault: number | null,
): { placeholder: string; hint: string } {
    if (project !== null) {
        return {
            placeholder: `${formatNumber(project)} (project)`,
            hint: `The limit of the project also applies: ${formatNumber(project)} events each minute.`,
        };
    }

    if (byDefault === null) {
        return {
            placeholder: 'No limit',
            hint: 'If it is empty, the key has no limit.',
        };
    }

    return {
        placeholder: `${formatNumber(byDefault)} (default)`,
        hint: `If it is empty, the default of the project applies: ${formatNumber(byDefault)} events each minute. A limit here replaces the default.`,
    };
}

/**
 * The form of a changed key. An edit changes the name, the rate limit and
 * the allowed origins of a browser key, never the value.
 */
export function KeyForm({
    open,
    onOpenChange,
    projectId,
    projectKey,
    projectRateLimit,
    defaultRateLimit,
    onFlash,
}: KeyFormProps) {
    // Only a Mothtrap browser key can have allowed origins.
    const browserKey =
        projectKey.kind === 'rustybar' && projectKey.scope === 'browser';
    const form = useForm({
        name: projectKey.name,
        rate_limit_per_minute:
            projectKey.rate_limit_per_minute?.toString() ?? '',
        allowed_origins: (projectKey.allowed_origins ?? []).join('\n'),
    });
    const { failure, clear, handlers } = useSaveFailure();
    const returnFocus = useRef<Element | null>(null);
    const errors = form.errors as Record<string, string | undefined>;

    function save(): void {
        clear();
        form.transform(({ name, rate_limit_per_minute, allowed_origins }) => ({
            name,
            rate_limit_per_minute: limitValue(rate_limit_per_minute),
            ...(browserKey
                ? { allowed_origins: originList(allowed_origins) }
                : {}),
        }));
        form.submit(update({ project: projectId, key: projectKey.id }), {
            preserveScroll: true,
            preserveState: true,
            onFlash,
            onSuccess: () => onOpenChange(false),
            ...handlers,
        });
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
                        {`Edit the ${keyPhrase(projectKey.name)}`}
                    </DialogTitle>
                    <DialogDescription>
                        The value of the key does not change, so the SDKs keep
                        working.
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
                    <Field
                        name="rate_limit_per_minute"
                        id="key-limit"
                        label="Rate limit (events each minute)"
                        {...limitHelp(projectRateLimit, defaultRateLimit)}
                        type="number"
                        inputMode="numeric"
                        min={1}
                        max={1000000}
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
                            Save the key
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
