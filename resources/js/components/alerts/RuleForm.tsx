import { useForm } from '@inertiajs/react';
import type { RefObject } from 'react';
import { useRef } from 'react';

import { ChannelPicker } from '@/components/alerts/ChannelPicker';
import { TRIGGER_LABELS } from '@/components/alerts/RuleList';
import { Field } from '@/components/common/Field';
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
import { useBackCloses } from '@/hooks/use-back-closes';
import { useSaveFailure } from '@/hooks/use-request-failure';
import { moreEnvironments } from '@/lib/environments';
import { store, update } from '@/routes/projects/alerts';
import type { AlertChannel, AlertRule, AlertTrigger } from '@/types/alerts';
import type { ProjectRef } from '@/types/projects';

/** What a selected minimum level does for each trigger. */
const LEVEL_HINTS: Record<AlertTrigger, string> = {
    new_issue:
        'The rule also sends one alert when an issue gets worse and reaches this level.',
    regression:
        'If the issue comes back below this level, the rule sends the alert when the issue reaches the level.',
    threshold: 'The rule counts only the events of this level or more severe.',
};

/** What a selected environment does for each trigger. */
const ENVIRONMENT_HINTS: Record<AlertTrigger, string> = {
    new_issue:
        'The rule looks only at the event that starts the issue or raises its level. If that event is from another environment, the rule sends no alert.',
    regression:
        'The rule looks only at the event that opens the issue again or raises its level. If that event is from another environment, the rule sends no alert.',
    threshold: 'The rule counts only the events of this environment.',
};

type RuleFormProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    project: ProjectRef;
    /** The rule to edit, or null to add a rule. */
    rule: AlertRule | null;
    channels: AlertChannel[];
    /** The environments that are not hidden. */
    environments: string[];
    /** The number of environments that the server does not send. */
    omittedEnvironments?: number;
    levels: string[];
    triggers: AlertTrigger[];
    /** Gets the focus when the button that opened the form is gone. */
    fallbackFocus?: RefObject<HTMLElement | null>;
};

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
    omittedEnvironments = 0,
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
    const { failure, clear, handlers } = useSaveFailure();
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
        clear();
        form.submit(
            rule === null
                ? store(project.id)
                : update({ project: project.id, alertRule: rule.id }),
            {
                preserveScroll: true,
                preserveState: true,
                onSuccess: () => onOpenChange(false),
                ...handlers,
            },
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
                    <SaveFailureBanner
                        title="The rule was not saved."
                        failure={failure}
                        processing={form.processing}
                    />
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
                                    hint="In this time, the rule sends at most one alert for each issue. With 0, the rule has no cooldown."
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
                                    ? omittedEnvironments > 0
                                        ? 'This environment is hidden or is not in the list. The rule still uses it.'
                                        : 'This environment is hidden. The rule still uses it.'
                                    : form.data.environment !== ''
                                      ? ENVIRONMENT_HINTS[form.data.trigger]
                                      : omittedEnvironments > 0
                                        ? moreEnvironments(omittedEnvironments)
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
                            hint={
                                form.data.min_level !== ''
                                    ? LEVEL_HINTS[form.data.trigger]
                                    : undefined
                            }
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
                    <ChannelPicker
                        channels={channels}
                        selected={form.data.channel_ids}
                        onChange={(ids) => form.setData('channel_ids', ids)}
                        error={channelError}
                    />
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
