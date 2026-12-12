<script setup lang="ts">
import { Head, router, useForm, usePage } from '@inertiajs/vue3';
import {
    Mail,
    MessageSquare,
    Plus,
    Send,
    TriangleAlert,
    Webhook,
} from '@lucide/vue';
import type { LucideIcon } from '@lucide/vue';
import { computed, ref } from 'vue';

import CopyField from '@/components/common/CopyField.vue';
import EmptyState from '@/components/common/EmptyState.vue';
import PageHeader from '@/components/common/PageHeader.vue';
import InputError from '@/components/InputError.vue';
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
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { formatDateTime, timeAgo } from '@/lib/format';
import {
    destroy as destroyChannel,
    store as storeChannel,
    test as testChannel,
    update as updateChannel,
} from '@/routes/channels';

type Channel = {
    id: number;
    type: 'email' | 'slack' | 'discord' | 'webhook';
    name: string;
    is_active: boolean;
    target: string;
    editable: Record<string, { value: string | null; set: boolean }> | null;
    last_error: string | null;
    last_error_at: string | null;
    rules_count: number;
};

type Field = {
    name: string;
    label: string;
    input: string;
    secret: boolean;
    placeholder: string | null;
};

const props = defineProps<{
    channels: Channel[];
    types: string[];
    fields: Record<string, Field[]>;
    can: { manage: boolean };
}>();

const typeInfo: Record<
    string,
    { label: string; icon: LucideIcon; hint: string }
> = {
    email: {
        label: 'Email',
        icon: Mail,
        hint: 'Sends with the mail settings of this instance (MAIL_MAILER).',
    },
    slack: {
        label: 'Slack',
        icon: MessageSquare,
        hint: 'Make an incoming webhook in Slack. The URL starts with https://hooks.slack.com/.',
    },
    discord: {
        label: 'Discord',
        icon: MessageSquare,
        hint: 'In Discord, open the channel settings, Integrations, Webhooks.',
    },
    webhook: {
        label: 'Webhook',
        icon: Webhook,
        hint: 'A signed JSON POST to your URL. Check X-Rustybar-Signature with the secret.',
    },
};

const page = usePage();

// The shared prop mail_health is null when email alerts leave the server.
const mailHealth = computed(() =>
    typeof page.props.mail_health === 'string' &&
    props.channels.some((channel) => channel.type === 'email')
        ? page.props.mail_health
        : null,
);

const open = ref(false);
const editing = ref<Channel | null>(null);
const deleting = ref<Channel | null>(null);
const testing = ref<number | null>(null);
const newSecret = ref<string | null>(null);

const form = useForm({
    type: 'email',
    name: '',
    values: {} as Record<string, string>,
    is_active: true,
    rotate_secret: false,
});

function fieldError(name: string): string | undefined {
    return (form.errors as Record<string, string | undefined>)[name];
}

function isStoredSecret(field: Field): boolean {
    return (
        field.secret && (editing.value?.editable?.[field.name]?.set ?? false)
    );
}

function openCreate(type: string): void {
    form.reset();
    form.clearErrors();
    form.type = type;
    form.name = typeInfo[type]?.label ?? type;
    editing.value = null;
    open.value = true;
}

function openEdit(channel: Channel): void {
    form.clearErrors();
    form.type = channel.type;
    form.name = channel.name;
    form.values = Object.fromEntries(
        (props.fields[channel.type] ?? []).map((field) => [
            field.name,
            channel.editable?.[field.name]?.value ?? '',
        ]),
    );
    form.is_active = channel.is_active;
    form.rotate_secret = false;
    editing.value = channel;
    open.value = true;
}

function save(): void {
    // The type is fixed after the create, so an update does not send it.
    form.transform(({ values, ...data }) => ({
        ...data,
        ...values,
        type: editing.value ? undefined : data.type,
    })).submit(
        editing.value ? updateChannel(editing.value.id) : storeChannel(),
        {
            preserveScroll: true,
            onFlash: (flash) => {
                const secret = (flash as Record<string, unknown>)
                    .channel_secret;

                if (typeof secret === 'string') {
                    newSecret.value = secret;
                }
            },
            onSuccess: () => (open.value = false),
        },
    );
}

function sendTest(channel: Channel): void {
    router.post(
        testChannel(channel.id).url,
        {},
        {
            preserveScroll: true,
            onStart: () => (testing.value = channel.id),
            onFinish: () => (testing.value = null),
        },
    );
}

function remove(): void {
    if (deleting.value) {
        router.delete(destroyChannel(deleting.value.id).url, {
            preserveScroll: true,
            onFinish: () => (deleting.value = null),
        });
    }
}
</script>

<template>
    <Head title="Notification channels" />

    <div class="mx-auto flex w-full max-w-5xl flex-col gap-6 px-4 py-6 sm:px-6">
        <PageHeader
            title="Notification channels"
            description="The places where alerts go. The alert rules of each project choose their channels."
        >
            <template #actions>
                <template v-if="can.manage">
                    <Button
                        v-for="type in types"
                        :key="type"
                        size="sm"
                        variant="outline"
                        @click="openCreate(type)"
                    >
                        <Plus /> {{ typeInfo[type]?.label ?? type }}
                    </Button>
                </template>
            </template>
        </PageHeader>

        <p
            v-if="mailHealth"
            class="flex items-start gap-2 rounded-lg border border-amber-600/30 bg-amber-500/10 px-4 py-3 text-sm"
            role="status"
        >
            <TriangleAlert
                class="mt-0.5 size-4 shrink-0 text-amber-700 dark:text-amber-400"
                aria-hidden="true"
            />
            {{ mailHealth }}
        </p>

        <div
            v-if="newSecret"
            class="grid gap-2 rounded-xl border bg-card p-4 shadow-sm"
            role="status"
        >
            <p class="text-sm font-medium">Copy the signing secret now</p>
            <p class="text-xs text-muted-foreground">
                rustybar shows it only one time. To get a new secret, edit the
                channel and make a new signing secret.
            </p>
            <CopyField :value="newSecret" label="the signing secret" />
            <div>
                <Button size="sm" variant="outline" @click="newSecret = null"
                    >Done</Button
                >
            </div>
        </div>

        <ul v-if="channels.length" class="flex flex-col gap-3">
            <li
                v-for="channel in channels"
                :key="channel.id"
                class="rounded-xl border bg-card p-4 shadow-sm"
            >
                <div
                    class="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between"
                >
                    <div class="flex min-w-0 gap-3">
                        <span
                            class="mt-0.5 flex size-8 shrink-0 items-center justify-center rounded-md border bg-muted/40"
                        >
                            <component
                                :is="typeInfo[channel.type]?.icon ?? Webhook"
                                class="size-4"
                            />
                        </span>
                        <div class="min-w-0">
                            <div class="flex flex-wrap items-center gap-2">
                                <h2 class="font-medium break-words">
                                    {{ channel.name }}
                                </h2>
                                <span
                                    class="rounded-sm border px-1.5 font-mono text-[11px]"
                                    >{{ channel.type }}</span
                                >
                                <span
                                    v-if="!channel.is_active"
                                    class="rounded-sm bg-muted px-1.5 text-[11px] text-muted-foreground"
                                    >Paused</span
                                >
                            </div>
                            <p
                                class="mt-0.5 font-mono text-xs break-all text-muted-foreground"
                            >
                                {{ channel.target }}
                            </p>
                            <p class="mt-1 text-xs text-muted-foreground">
                                {{
                                    channel.rules_count === 1
                                        ? '1 rule sends here.'
                                        : `${channel.rules_count} rules send here.`
                                }}
                            </p>
                        </div>
                    </div>
                    <div
                        v-if="can.manage"
                        class="flex shrink-0 flex-wrap gap-1"
                    >
                        <Button
                            size="sm"
                            variant="outline"
                            :disabled="testing === channel.id"
                            @click="sendTest(channel)"
                        >
                            <Send />
                            {{
                                testing === channel.id
                                    ? 'Sending'
                                    : 'Send a test'
                            }}
                        </Button>
                        <Button
                            size="sm"
                            variant="ghost"
                            @click="openEdit(channel)"
                            >Edit</Button
                        >
                        <Button
                            size="sm"
                            variant="ghost"
                            class="text-red-600 dark:text-red-400"
                            @click="deleting = channel"
                            >Delete</Button
                        >
                    </div>
                </div>
                <p
                    v-if="channel.last_error"
                    class="mt-3 rounded-md border border-red-600/30 bg-red-500/10 px-3 py-2 text-xs break-words text-red-700 dark:text-red-400"
                    role="status"
                >
                    The last send failed
                    <span :title="formatDateTime(channel.last_error_at)">{{
                        timeAgo(channel.last_error_at)
                    }}</span>:
                    <span class="font-mono">{{ channel.last_error }}</span>
                </p>
            </li>
        </ul>
        <EmptyState
            v-else
            title="No notification channels."
            :description="
                can.manage
                    ? 'Add an email address, a Slack or Discord webhook, or your own webhook.'
                    : 'Ask an admin to add a channel.'
            "
        />

        <Dialog v-model:open="open">
            <DialogContent class="sm:max-w-md">
                <DialogHeader>
                    <DialogTitle>{{
                        editing
                            ? `Edit ${editing.name}`
                            : `New ${typeInfo[form.type]?.label ?? form.type} channel`
                    }}</DialogTitle>
                    <DialogDescription>{{
                        typeInfo[form.type]?.hint
                    }}</DialogDescription>
                </DialogHeader>
                <form class="grid gap-4" @submit.prevent="save">
                    <div class="grid gap-2">
                        <Label for="channel-name">Name</Label>
                        <Input
                            id="channel-name"
                            v-model="form.name"
                            required
                            maxlength="255"
                        />
                        <InputError :message="form.errors.name" />
                    </div>
                    <div
                        v-for="field in fields[form.type] ?? []"
                        :key="field.name"
                        class="grid gap-2"
                    >
                        <Label :for="`channel-${field.name}`">{{
                            field.label
                        }}</Label>
                        <Input
                            :id="`channel-${field.name}`"
                            v-model="form.values[field.name]"
                            :type="field.input"
                            :required="!isStoredSecret(field)"
                            :placeholder="
                                isStoredSecret(field)
                                    ? 'Set. Leave empty to keep the stored value.'
                                    : (field.placeholder ?? undefined)
                            "
                            :class="{ 'font-mono': field.secret }"
                        />
                        <InputError :message="fieldError(field.name)" />
                    </div>
                    <template v-if="editing">
                        <label class="flex items-center gap-2 text-sm">
                            <Checkbox v-model="form.is_active" /> Send alerts to
                            this channel
                        </label>
                        <label
                            v-if="form.type === 'webhook'"
                            class="flex items-center gap-2 text-sm"
                        >
                            <Checkbox v-model="form.rotate_secret" /> Make a new
                            signing secret
                        </label>
                    </template>
                    <DialogFooter>
                        <Button
                            type="button"
                            variant="outline"
                            @click="open = false"
                            >Cancel</Button
                        >
                        <Button type="submit" :disabled="form.processing">{{
                            editing ? 'Save' : 'Add the channel'
                        }}</Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>

        <Dialog
            :open="deleting !== null"
            @update:open="(value) => !value && (deleting = null)"
        >
            <DialogContent class="sm:max-w-md">
                <DialogHeader>
                    <DialogTitle>Delete {{ deleting?.name }}?</DialogTitle>
                    <DialogDescription
                        >The alert rules stop to send here. The rules
                        stay.</DialogDescription
                    >
                </DialogHeader>
                <DialogFooter>
                    <Button variant="outline" @click="deleting = null"
                        >Cancel</Button
                    >
                    <Button variant="destructive" @click="remove"
                        >Delete the channel</Button
                    >
                </DialogFooter>
            </DialogContent>
        </Dialog>
    </div>
</template>
