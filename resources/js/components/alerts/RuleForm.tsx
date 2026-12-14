import { Link, useForm } from '@inertiajs/react';
import type { RefObject } from 'react';
import { useEffect, useEffectEvent, useRef, useState } from 'react';

import { TRIGGER_LABELS } from '@/components/alerts/RuleList';
import { Banner } from '@/components/common/Banner';
import { Field } from '@/components/common/Field';
import { SelectField } from '@/components/common/SelectField';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Label } from '@/components/ui/label';
import { NativeSelectOption } from '@/components/ui/native-select';
import { channelTypeLabel } from '@/lib/channels';
import { httpErrorMessage } from '@/lib/http-errors';
import { index as channelsIndex } from '@/routes/channels';
import { store, update } from '@/routes/projects/alerts';
import type { AlertChannel, AlertRule, AlertTrigger } from '@/types/alerts';
import type { ProjectRef } from '@/types/projects';

type RuleFormProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    project: ProjectRef;
    /** The rule to edit, or null to add a rule. */
    rule: AlertRule | null;
    channels: AlertChannel[];
    /** The environments that are not hidden. */
    environments: string[];
    levels: string[];
    triggers: AlertTrigger[];
    /** Gets the focus when the button that opened the form is gone. */
    fallbackFocus?: RefObject<HTMLElement | null>;
};

/**
 * The Back button of the browser closes the dialog, and the page stays.
 * When the dialog opens, the hook moves the history entry of the page up
 * one place and leaves an entry with a null state below it. Inertia gets
 * the popstate event first, and for a null state it keeps the current page
 * and scrolls to the top. The hook then gives the entry its Inertia state
 * again and restores the scroll position. When the dialog closes in a
 * different way, the hook goes back to that entry itself.
 */
function useBackCloses(open: boolean, onBack: () => void): void {
    const close = useEffectEvent(onBack);

    useEffect(() => {
        if (!open) {
            return;
        }

        const href = window.location.href;
        const scroll = { x: window.scrollX, y: window.scrollY };
        let latest: unknown = window.history.state;
        let entryOnTop = true;
        window.history.replaceState(null, '', href);
        window.history.pushState(latest, '', href);

        function restore(): void {
            window.history.replaceState(latest, '', href);
            window.scrollTo(scroll.x, scroll.y);
        }

        function onPopState(): void {
            entryOnTop = false;
            restore();
            close();
        }

        window.addEventListener('popstate', onPopState, { once: true });

        return () => {
            window.removeEventListener('popstate', onPopState);

            if (!entryOnTop) {
                return;
            }

            // The timeout lets Inertia write a saved page into the entry
            // first. The entry below then gets that newer page.
            window.setTimeout(() => {
                // A link in the form went to a different page.
                if (window.location.href !== href) {
                    return;
                }

                latest = window.history.state;
                window.addEventListener('popstate', restore, { once: true });
                window.history.back();
            });
        };
    }, [open]);
}

/**
 * The form of a new or a changed alert rule. The environment select keeps
 * the current environment of the rule, also when that environment is
 * hidden. Thus a save never changes the scope of the rule by itself.
 */
export function RuleForm({
    open,
    onOpenChange,
    project,
    rule,
    channels,
    environments,
    levels,
    triggers,
    fallbackFocus,
}: RuleFormProps) {
    const form = useForm({
        name: rule?.name ?? '',
        trigger: rule?.trigger ?? triggers[0] ?? 'new_issue',
        threshold_count: String(rule?.threshold_count ?? 100),
        threshold_window_minutes: String(rule?.threshold_window_minutes ?? 60),
        environment: rule?.environment ?? '',
        min_level: rule?.min_level ?? '',
        cooldown_minutes: String(rule?.cooldown_minutes ?? 60),
        is_active: rule?.is_active ?? true,
        channel_ids:
            rule?.channel_ids ??
            channels
                .filter((channel) => channel.is_active)
                .map((channel) => channel.id),
    });
    const [failure, setFailure] = useState<string | null>(null);
    const returnFocus = useRef<Element | null>(null);
    const errors = form.errors as Record<string, string | undefined>;
    const channelError =
        errors.channel_ids ??
        Object.entries(errors).find(([key]) =>
            key.startsWith('channel_ids.'),
        )?.[1];
    const ruleEnvironment = rule?.environment ?? null;
    const hiddenEnvironment =
        ruleEnvironment !== null && !environments.includes(ruleEnvironment)
            ? ruleEnvironment
            : null;

    useBackCloses(open, () => onOpenChange(false));

    function save(): void {
        setFailure(null);
        form.submit(
            rule === null
                ? store(project.id)
                : update({ project: project.id, alertRule: rule.id }),
            {
                preserveScroll: true,
                preserveState: true,
                onSuccess: () => onOpenChange(false),
                // The form shows the failure with Try again, in place of a toast.
                onHttpException: (response) => {
                    setFailure(httpErrorMessage(response.status));

                    return false;
                },
                onNetworkError: () => {
                    setFailure(
                        'The connection failed. Check the network, then try again.',
                    );

                    return false;
                },
            },
        );
    }

    function toggleChannel(id: number, checked: boolean): void {
        form.setData(
            'channel_ids',
            checked
                ? [...form.data.channel_ids, id]
                : form.data.channel_ids.filter((item) => item !== id),
        );
    }

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent
                className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-lg"
                onOpenAutoFocus={() => {
                    returnFocus.current = document.activeElement;
                }}
                onCloseAutoFocus={(event) => {
                    event.preventDefault();
                    const opener = returnFocus.current;

                    if (opener instanceof HTMLElement && opener.isConnected) {
                        opener.focus();
                    } else {
                        fallbackFocus?.current?.focus();
                    }
                }}
            >
                <DialogHeader>
                    <DialogTitle className="break-words">
                        {rule ? `Edit ${rule.name}` : 'New alert rule'}
                    </DialogTitle>
                    <DialogDescription>
                        The rule applies to the issues of {project.name}.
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
                    {failure && (
                        <Banner
                            variant="destructive"
                            title="The rule was not saved."
                            action={
                                <Button
                                    type="submit"
                                    variant="outline"
                                    size="sm"
                                    loading={form.processing}
                                >
                                    Try again
                                </Button>
                            }
                        >
                            {failure}
                        </Banner>
                    )}
                    <Field
                        name="name"
                        id="rule-name"
                        label="Name"
                        required
                        maxLength={255}
                        value={form.data.name}
                        error={errors.name}
                        onChange={(event) =>
                            form.setData('name', event.target.value)
                        }
                    />
                    <SelectField
                        name="trigger"
                        id="rule-trigger"
                        label="Send when"
                        value={form.data.trigger}
                        error={errors.trigger}
                        onChange={(event) =>
                            form.setData(
                                'trigger',
                                event.target.value as AlertTrigger,
                            )
                        }
                    >
                        {triggers.map((trigger) => (
                            <NativeSelectOption key={trigger} value={trigger}>
                                {TRIGGER_LABELS[trigger] ?? trigger}
                            </NativeSelectOption>
                        ))}
                    </SelectField>
                    {form.data.trigger === 'threshold' && (
                        <div className="grid grid-cols-1 gap-6 sm:grid-cols-2">
                            <Field
                                name="threshold_count"
                                id="rule-count"
                                label="Events"
                                type="number"
                                inputMode="numeric"
                                min={1}
                                required
                                value={form.data.threshold_count}
                                error={errors.threshold_count}
                                onChange={(event) =>
                                    form.setData(
                                        'threshold_count',
                                        event.target.value,
                                    )
                                }
                            />
                            <Field
                                name="threshold_window_minutes"
                                id="rule-window"
                                label="In minutes"
                                type="number"
                                inputMode="numeric"
                                min={1}
                                max={10080}
                                required
                                value={form.data.threshold_window_minutes}
                                error={errors.threshold_window_minutes}
                                onChange={(event) =>
                                    form.setData(
                                        'threshold_window_minutes',
                                        event.target.value,
                                    )
                                }
                            />
                            <div className="sm:col-span-2">
                                <Field
                                    name="cooldown_minutes"
                                    id="rule-cooldown"
                                    label="Cooldown (minutes)"
                                    type="number"
                                    inputMode="numeric"
                                    min={0}
                                    max={10080}
                                    required
                                    hint="The rule sends at most one alert in this time."
                                    value={form.data.cooldown_minutes}
                                    error={errors.cooldown_minutes}
                                    onChange={(event) =>
                                        form.setData(
                                            'cooldown_minutes',
                                            event.target.value,
                                        )
                                    }
                                />
                            </div>
                        </div>
                    )}
                    <div className="grid grid-cols-1 gap-6 sm:grid-cols-2">
                        <SelectField
                            name="environment"
                            id="rule-environment"
                            label="Environment"
                            value={form.data.environment}
                            error={errors.environment}
                            hint={
                                hiddenEnvironment !== null &&
                                form.data.environment === hiddenEnvironment
                                    ? 'This environment is hidden. The rule still uses it.'
                                    : undefined
                            }
                            onChange={(event) =>
                                form.setData('environment', event.target.value)
                            }
                        >
                            <NativeSelectOption value="">
                                All environments
                            </NativeSelectOption>
                            {hiddenEnvironment !== null && (
                                <NativeSelectOption value={hiddenEnvironment}>
                                    {hiddenEnvironment}
                                </NativeSelectOption>
                            )}
                            {environments.map((name) => (
                                <NativeSelectOption key={name} value={name}>
                                    {name}
                                </NativeSelectOption>
                            ))}
                        </SelectField>
                        <SelectField
                            name="min_level"
                            id="rule-level"
                            label="Level"
                            value={form.data.min_level}
                            error={errors.min_level}
                            onChange={(event) =>
                                form.setData('min_level', event.target.value)
                            }
                        >
                            <NativeSelectOption value="">
                                All levels
                            </NativeSelectOption>
                            {levels.map((level) => (
                                <NativeSelectOption key={level} value={level}>
                                    {level} or more severe
                                </NativeSelectOption>
                            ))}
                        </SelectField>
                    </div>
                    <fieldset
                        className="flex min-w-0 flex-col gap-1"
                        aria-describedby={
                            channelError ? 'rule-channels-error' : undefined
                        }
                    >
                        <legend className="mb-1 text-sm font-medium">
                            Channels
                        </legend>
                        {channels.length === 0 ? (
                            <p className="text-sm text-muted-foreground">
                                No channel yet. A rule sends nothing until it
                                has a channel.{' '}
                                <Link
                                    href={channelsIndex()}
                                    className="rounded-sm font-medium text-foreground underline underline-offset-2 focus-ring"
                                >
                                    Add a channel
                                </Link>
                            </p>
                        ) : (
                            channels.map((channel) => (
                                <div
                                    key={channel.id}
                                    className="flex min-h-10 items-center gap-3"
                                >
                                    <Checkbox
                                        id={`rule-channel-${channel.id}`}
                                        checked={form.data.channel_ids.includes(
                                            channel.id,
                                        )}
                                        onCheckedChange={(value) =>
                                            toggleChannel(
                                                channel.id,
                                                value === true,
                                            )
                                        }
                                    />
                                    <Label
                                        htmlFor={`rule-channel-${channel.id}`}
                                        className="min-w-0 flex-wrap font-normal break-all"
                                    >
                                        {channel.name}
                                        <span className="text-muted-foreground">
                                            {channelTypeLabel(channel.type)}
                                            {!channel.is_active && ' (paused)'}
                                        </span>
                                    </Label>
                                </div>
                            ))
                        )}
                        {channelError && (
                            <p
                                id="rule-channels-error"
                                className="text-sm text-destructive"
                            >
                                {channelError}
                            </p>
                        )}
                    </fieldset>
                    <DialogFooter>
                        <Button
                            type="button"
                            variant="outline"
                            onClick={() => onOpenChange(false)}
                        >
                            Cancel
                        </Button>
                        <Button type="submit" loading={form.processing}>
                            Save the rule
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
