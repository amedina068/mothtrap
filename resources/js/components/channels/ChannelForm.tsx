import { useForm } from '@inertiajs/react';
import { useRef, useState } from 'react';

import type { Channel, ChannelField } from '@/components/channels/ChannelList';
import {
    CHANNEL_TYPES,
    channelTypeLabel,
} from '@/components/channels/ChannelList';
import { Banner } from '@/components/common/Banner';
import { Field } from '@/components/common/Field';
import { Badge } from '@/components/ui/badge';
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
import {
    NativeSelect,
    NativeSelectOption,
} from '@/components/ui/native-select';
import { httpErrorMessage } from '@/lib/http-errors';
import { store, update } from '@/routes/channels';

type ChannelFormProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    /** The channel to edit, or null to add a channel. */
    channel: Channel | null;
    types: string[];
    fields: Record<string, ChannelField[]>;
    /** Gets a new signing secret. The server sends it one time. */
    onNewSecret: (secret: string) => void;
};

const SET_HINT =
    'A value is set. It stays hidden. Leave the field empty to keep it.';

function CheckboxRow({
    id,
    label,
    checked,
    onChange,
}: {
    id: string;
    label: string;
    checked: boolean;
    onChange: (checked: boolean) => void;
}) {
    return (
        <div className="flex min-h-10 items-center gap-3">
            <Checkbox
                id={id}
                checked={checked}
                onCheckedChange={(value) => onChange(value === true)}
            />
            <Label htmlFor={id} className="font-normal">
                {label}
            </Label>
        </div>
    );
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
}: ChannelFormProps) {
    const form = useForm({
        type: channel?.type ?? types[0] ?? 'email',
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
    const [failure, setFailure] = useState<string | null>(null);
    const returnFocus = useRef<Element | null>(null);
    const errors = form.errors as Record<string, string | undefined>;
    const isSet = (name: string) => channel?.editable?.[name]?.set ?? false;

    function save(): void {
        setFailure(null);
        // The type is fixed after the create, so an update does not send it.
        form.transform(({ values, type, ...data }) => ({
            ...data,
            ...values,
            ...(channel ? {} : { type }),
        }));
        form.submit(channel ? update(channel.id) : store(), {
            preserveScroll: true,
            onFlash: (flash) => {
                const secret = (flash as Record<string, unknown>)
                    .channel_secret;

                if (typeof secret === 'string') {
                    onNewSecret(secret);
                }
            },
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
                    {failure && (
                        <Banner
                            variant="destructive"
                            title="The channel was not saved."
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
                    {!channel && (
                        <div className="grid gap-2">
                            <Label htmlFor="channel-type">Type</Label>
                            <NativeSelect
                                id="channel-type"
                                value={form.data.type}
                                aria-invalid={errors.type ? true : undefined}
                                onChange={(event) =>
                                    form.setData('type', event.target.value)
                                }
                            >
                                {types.map((type) => (
                                    <NativeSelectOption key={type} value={type}>
                                        {channelTypeLabel(type)}
                                    </NativeSelectOption>
                                ))}
                            </NativeSelect>
                            {errors.type && (
                                <p className="text-sm text-destructive">
                                    {errors.type}
                                </p>
                            )}
                        </div>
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

                        return (
                            <Field
                                key={`${form.data.type}-${field.name}`}
                                name={field.name}
                                id={`channel-${field.name}`}
                                label={field.label}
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
                                error={errors[field.name]}
                                value={form.data.values[field.name] ?? ''}
                                onChange={(event) =>
                                    form.setData('values', {
                                        ...form.data.values,
                                        [field.name]: event.target.value,
                                    })
                                }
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
