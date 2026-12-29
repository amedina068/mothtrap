import { useForm, usePage } from '@inertiajs/react';
import { type RefObject, useRef } from 'react';

import { CheckboxRow } from '@/components/common/CheckboxRow';
import { Field } from '@/components/common/Field';
import { SaveFailureBanner } from '@/components/common/SaveFailureBanner';
import { SelectField } from '@/components/common/SelectField';
import { Badge } from '@/components/ui/badge';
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
import { useSaveFailure } from '@/hooks/use-request-failure';
import { CHANNEL_TYPES, channelTypeLabel } from '@/lib/channels';
import { store, update } from '@/routes/channels';
import type { Channel, ChannelField } from '@/types/channels';

type ChannelFormProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    /** The channel to edit, or null to add a channel. */
    channel: Channel | null;
    types: string[];
    fields: Record<string, ChannelField[]>;
    /** Gets a new signing secret. The server sends it one time. */
    onNewSecret: (secret: string) => void;
    /** Gets the id of a new channel. */
    onCreated: (id: number) => void;
    /** Gets the focus on close when the button that opened the form is gone. */
    fallbackFocus?: RefObject<HTMLElement | null>;
};

const SET_HINT =
    'A value is set. It stays hidden. Leave the field empty to keep it.';

/** The value of an input. A select has its first choice until a person changes it. */
function valueOf(
    values: Record<string, string>,
    { name, options }: ChannelField,
): string {
    return values[name] ?? options?.[0]?.value ?? '';
}

/**
 * The form of a new or a changed channel. The inputs come from `fields()`
 * of the type. A stored secret never comes back from the server, so its
 * input starts empty and shows the "Set" state.
 */
export function ChannelForm({
    open,
    onOpenChange,
    channel,
    types,
    fields,
    onNewSecret,
    onCreated,
    fallbackFocus,
}: ChannelFormProps) {
    const mailWorks = !usePage().props.mail_health;
    const works = (type: string) => type !== 'email' || mailWorks;
    const form = useForm({
        type: channel?.type ?? types.find(works) ?? 'email',
        name: channel?.name ?? '',
        values: Object.fromEntries(
            Object.entries(channel?.editable ?? {}).map(([name, value]) => [
                name,
                value.value ?? '',
            ]),
        ) as Record<string, string>,
        is_active: channel?.is_active ?? true,
        rotate_secret: false,
    });
    const { failure, clear, handlers } = useSaveFailure();
    const returnFocus = useRef<Element | null>(null);
    const errors = form.errors as Record<string, string | undefined>;
    const isSet = (name: string) => channel?.editable?.[name]?.set ?? false;

    function save(): void {
        clear();
        // The type is fixed after the create, so an update does not send it.
        // Send only the inputs of the type from fields(), so a webhook
        // edit does not send its `secret` key.
        form.transform(({ values, type, ...data }) => ({
            ...data,
            ...Object.fromEntries(
                (fields[type] ?? []).map((field) => [
                    field.name,
                    valueOf(values, field),
                ]),
            ),
            ...(channel ? {} : { type }),
        }));
        form.submit(channel ? update(channel.id) : store(), {
            preserveScroll: true,
            onFlash: (flash) => {
                const { channel_secret: secret, new_channel: id } =
                    flash as Record<string, unknown>;

                if (typeof secret === 'string') {
                    onNewSecret(secret);
                }

                if (typeof id === 'number') {
                    onCreated(id);
                }
            },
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
                    const opener = returnFocus.current;

                    if (opener instanceof HTMLElement && opener.isConnected) {
                        opener.focus();
                    } else {
                        fallbackFocus?.current?.focus();
                    }
                }}
            >
                <DialogHeader>
                    <DialogTitle>
                        {channel ? `Edit ${channel.name}` : 'Add a channel'}
                    </DialogTitle>
                    <DialogDescription>
                        {CHANNEL_TYPES[form.data.type]?.hint}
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
                        title="The channel was not saved."
                        failure={failure}
                        processing={form.processing}
                    />
                    {!channel && (
                        <SelectField
                            name="type"
                            id="channel-type"
                            label="Type"
                            hint={
                                works(form.data.type)
                                    ? undefined
                                    : 'This server does not send email. Set MAIL_MAILER to a mailer that sends email.'
                            }
                            value={form.data.type}
                            error={errors.type}
                            onChange={(event) =>
                                form.setData('type', event.target.value)
                            }
                        >
                            {types.map((type) => (
                                <NativeSelectOption key={type} value={type}>
                                    {channelTypeLabel(type)}
                                </NativeSelectOption>
                            ))}
                        </SelectField>
                    )}
                    <Field
                        name="name"
                        id="channel-name"
                        label="Name"
                        required
                        maxLength={255}
                        value={form.data.name}
                        error={errors.name}
                        onChange={(event) =>
                            form.setData('name', event.target.value)
                        }
                    />
                    {(fields[form.data.type] ?? []).map((field) => {
                        const stored = field.secret && isSet(field.name);
                        const shared = {
                            name: field.name,
                            id: `channel-${field.name}`,
                            label: field.label,
                            error: errors[field.name],
                            value: valueOf(form.data.values, field),
                            onChange: (event: { target: { value: string } }) =>
                                form.setData('values', {
                                    ...form.data.values,
                                    [field.name]: event.target.value,
                                }),
                        };
                        const key = `${form.data.type}-${field.name}`;

                        if (field.options) {
                            return (
                                <SelectField key={key} {...shared}>
                                    {field.options.map(({ value, label }) => (
                                        <NativeSelectOption
                                            key={value}
                                            value={value}
                                        >
                                            {label}
                                        </NativeSelectOption>
                                    ))}
                                </SelectField>
                            );
                        }

                        return (
                            <Field
                                key={key}
                                {...shared}
                                type={field.input}
                                required={!stored}
                                autoComplete="off"
                                spellCheck={false}
                                className={field.secret ? 'font-mono' : ''}
                                placeholder={field.placeholder ?? undefined}
                                labelAddon={
                                    stored && (
                                        <Badge variant="secondary">Set</Badge>
                                    )
                                }
                                hint={stored ? SET_HINT : undefined}
                            />
                        );
                    })}
                    {channel && (
                        <div className="flex flex-col gap-2">
                            {isSet('secret') && (
                                <div className="flex items-center justify-between gap-4 text-sm">
                                    <span className="font-medium">
                                        Signing secret
                                    </span>
                                    <Badge variant="secondary">Set</Badge>
                                </div>
                            )}
                            {channel.type === 'webhook' && (
                                <CheckboxRow
                                    id="channel-rotate-secret"
                                    label="Make a new signing secret"
                                    checked={form.data.rotate_secret}
                                    onChange={(checked) =>
                                        form.setData('rotate_secret', checked)
                                    }
                                />
                            )}
                            <CheckboxRow
                                id="channel-is-active"
                                label="Send alerts to this channel"
                                checked={form.data.is_active}
                                onChange={(checked) =>
                                    form.setData('is_active', checked)
                                }
                            />
                        </div>
                    )}
                    <DialogFooter>
                        <Button
                            type="button"
                            variant="outline"
                            onClick={() => onOpenChange(false)}
                        >
                            Cancel
                        </Button>
                        <Button type="submit" loading={form.processing}>
                            {channel ? 'Save the channel' : 'Add the channel'}
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
