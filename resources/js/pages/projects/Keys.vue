<script setup lang="ts">
import { Head, router, useForm } from '@inertiajs/vue3';
import { Eye, Plus, RefreshCw } from '@lucide/vue';
import { computed, ref } from 'vue';

import CopyField from '@/components/common/CopyField.vue';
import NativeSelect from '@/components/common/NativeSelect.vue';
import PageHeader from '@/components/common/PageHeader.vue';
import InputError from '@/components/InputError.vue';
import { Button } from '@/components/ui/button';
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
    reveal as revealKey,
    rotate as rotateKey,
    store as storeKey,
    update as updateKey,
} from '@/routes/projects/keys';
import type { ProjectRef } from '@/types/rustybar';

type Key = {
    id: number;
    name: string;
    kind: 'sentry' | 'rollbar';
    public_key: string;
    // True for a post_server_item token. The page always masks it.
    masked: boolean;
    scope: string | null;
    is_active: boolean;
    rate_limit_per_minute: number | null;
    last_used_at: string | null;
    created_at: string | null;
    dsn: string | null;
};

const props = defineProps<{
    project: ProjectRef;
    keys: Key[];
    rollbar: { endpoint: string; item_url: string };
    scopes: string[];
    can: { manage: boolean };
}>();

const sentryKeys = computed(() =>
    props.keys.filter((key) => key.kind === 'sentry'),
);
const rollbarKeys = computed(() =>
    props.keys.filter((key) => key.kind === 'rollbar'),
);

const createOpen = ref(false);
const createForm = useForm({
    name: '',
    kind: 'sentry',
    scope: 'post_server_item',
    rate_limit_per_minute: '' as string | number,
});

const editing = ref<Key | null>(null);
const editForm = useForm({
    name: '',
    rate_limit_per_minute: '' as string | number,
});
const rotating = ref<Key | null>(null);
// A new server token, from the flash of a create or rotate. It shows one time.
const newServerToken = ref<{ id: number; name: string; value: string } | null>(
    null,
);

function showServerToken(flash: Record<string, unknown>): void {
    const token = flash.server_token as
        { id: number; name: string; value: string } | undefined;

    if (token) {
        newServerToken.value = token;
    }
}

function openCreate(kind: 'sentry' | 'rollbar'): void {
    createForm.reset();
    createForm.kind = kind;
    createForm.name = kind === 'sentry' ? 'Sentry key' : 'Rollbar token';
    createOpen.value = true;
}

function create(): void {
    createForm
        .transform((data) => ({
            ...data,
            rate_limit_per_minute:
                data.rate_limit_per_minute === ''
                    ? null
                    : Number(data.rate_limit_per_minute),
        }))
        .submit(storeKey(props.project.id), {
            preserveScroll: true,
            onFlash: (flash) => showServerToken(flash),
            onSuccess: () => (createOpen.value = false),
        });
}

function openEdit(key: Key): void {
    editing.value = key;
    editForm.name = key.name;
    editForm.rate_limit_per_minute = key.rate_limit_per_minute ?? '';
}

function saveEdit(): void {
    if (!editing.value) {
        return;
    }

    editForm
        .transform((data) => ({
            ...data,
            rate_limit_per_minute:
                data.rate_limit_per_minute === ''
                    ? null
                    : Number(data.rate_limit_per_minute),
        }))
        .submit(
            updateKey({ project: props.project.id, key: editing.value.id }),
            {
                preserveScroll: true,
                onSuccess: () => (editing.value = null),
            },
        );
}

function setActive(key: Key, active: boolean): void {
    router.patch(
        updateKey({ project: props.project.id, key: key.id }).url,
        { is_active: active },
        { preserveScroll: true },
    );
}

function rotate(): void {
    if (!rotating.value) {
        return;
    }

    router.post(
        rotateKey({ project: props.project.id, key: rotating.value.id }).url,
        {},
        {
            preserveScroll: true,
            onFlash: (flash) => showServerToken(flash),
            onFinish: () => (rotating.value = null),
        },
    );
}

// The server asks for the password first, then flashes the token one time.
function reveal(key: Key): void {
    router.post(
        revealKey({ project: props.project.id, key: key.id }).url,
        {},
        {
            preserveScroll: true,
            onFlash: (flash) => showServerToken(flash),
        },
    );
}

const scopeOptions = computed(() =>
    props.scopes.map((scope) => ({ value: scope, label: scope })),
);
</script>

<template>
    <Head :title="`Keys - ${project.name}`" />

    <div class="mx-auto flex w-full max-w-5xl flex-col gap-8 px-4 py-6 sm:px-6">
        <PageHeader
            title="Client keys"
            description="The SDKs send events with these keys. A change reaches the ingest within 5 seconds."
        />

        <section class="flex flex-col gap-3" aria-labelledby="sentry-title">
            <div class="flex flex-wrap items-end justify-between gap-2">
                <div>
                    <h2 id="sentry-title" class="text-base font-semibold">
                        Sentry DSN
                    </h2>
                    <p class="text-sm text-muted-foreground">
                        Set the DSN option of the official Sentry SDK to this
                        value.
                    </p>
                </div>
                <Button
                    v-if="can.manage"
                    size="sm"
                    variant="outline"
                    @click="openCreate('sentry')"
                    ><Plus /> New DSN key</Button
                >
            </div>
            <ul class="flex flex-col gap-3">
                <li
                    v-for="key in sentryKeys"
                    :key="key.id"
                    class="rounded-xl border bg-card p-4 shadow-sm"
                >
                    <div
                        class="mb-3 flex flex-wrap items-center justify-between gap-2"
                    >
                        <div class="flex min-w-0 items-center gap-2">
                            <h3 class="text-sm font-medium break-all">
                                {{ key.name }}
                            </h3>
                            <span
                                :class="[
                                    'rounded-sm border px-1.5 text-[11px] font-medium',
                                    key.is_active
                                        ? 'border-emerald-600/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-400'
                                        : 'bg-muted text-muted-foreground',
                                ]"
                                >{{
                                    key.is_active ? 'Active' : 'Disabled'
                                }}</span
                            >
                        </div>
                        <div v-if="can.manage" class="flex gap-1">
                            <Button
                                size="sm"
                                variant="ghost"
                                @click="openEdit(key)"
                                >Edit</Button
                            >
                            <Button
                                size="sm"
                                variant="ghost"
                                @click="rotating = key"
                                ><RefreshCw /> Rotate</Button
                            >
                            <Button
                                size="sm"
                                variant="ghost"
                                @click="setActive(key, !key.is_active)"
                                >{{
                                    key.is_active ? 'Disable' : 'Enable'
                                }}</Button
                            >
                        </div>
                    </div>
                    <CopyField
                        v-if="key.dsn"
                        :value="key.dsn"
                        label="the DSN"
                        :muted="!key.is_active"
                    />
                    <p
                        class="mt-2 flex flex-wrap gap-x-4 gap-y-1 font-mono text-xs text-muted-foreground"
                    >
                        <span
                            >limit
                            {{
                                key.rate_limit_per_minute
                                    ? `${key.rate_limit_per_minute}/min`
                                    : 'none'
                            }}</span
                        >
                        <span :title="formatDateTime(key.last_used_at)"
                            >used
                            {{
                                key.last_used_at
                                    ? timeAgo(key.last_used_at)
                                    : 'never'
                            }}</span
                        >
                    </p>
                </li>
            </ul>
        </section>

        <section class="flex flex-col gap-3" aria-labelledby="rollbar-title">
            <div class="flex flex-wrap items-end justify-between gap-2">
                <div>
                    <h2 id="rollbar-title" class="text-base font-semibold">
                        Rollbar access tokens
                    </h2>
                    <p class="text-sm text-muted-foreground">
                        Set the endpoint of the Rollbar SDK to one of the URLs
                        below, and the access token to a token of this project.
                    </p>
                </div>
                <Button
                    v-if="can.manage"
                    size="sm"
                    variant="outline"
                    @click="openCreate('rollbar')"
                    ><Plus /> New token</Button
                >
            </div>
            <div class="grid gap-1.5">
                <span class="text-xs text-muted-foreground"
                    >Endpoint for rollbar-php, rollbar-laravel and pyrollbar
                    (the SDK adds item/)</span
                >
                <CopyField :value="rollbar.endpoint" label="the endpoint" />
            </div>
            <div class="grid gap-1.5">
                <span class="text-xs text-muted-foreground"
                    >Endpoint for rollbar.js</span
                >
                <CopyField
                    :value="rollbar.item_url"
                    label="the rollbar.js endpoint"
                />
            </div>
            <div
                v-if="newServerToken"
                class="grid gap-2 rounded-xl border bg-card p-4 shadow-sm"
                role="status"
            >
                <p class="text-sm font-medium">
                    Copy the server token {{ newServerToken.name }} now
                </p>
                <p class="text-xs text-muted-foreground">
                    rustybar shows it only one time. To get a new value, rotate
                    the token.
                </p>
                <CopyField
                    :value="newServerToken.value"
                    label="the server token"
                />
                <div>
                    <Button
                        size="sm"
                        variant="outline"
                        @click="newServerToken = null"
                        >Done</Button
                    >
                </div>
            </div>
            <ul class="flex flex-col gap-3">
                <li
                    v-for="key in rollbarKeys"
                    :key="key.id"
                    class="rounded-xl border bg-card p-4 shadow-sm"
                >
                    <div
                        class="mb-3 flex flex-wrap items-center justify-between gap-2"
                    >
                        <div class="flex min-w-0 flex-wrap items-center gap-2">
                            <h3 class="text-sm font-medium break-all">
                                {{ key.name }}
                            </h3>
                            <span
                                class="rounded-sm border px-1.5 font-mono text-[11px]"
                                >{{ key.scope }}</span
                            >
                            <span
                                :class="[
                                    'rounded-sm border px-1.5 text-[11px] font-medium',
                                    key.is_active
                                        ? 'border-emerald-600/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-400'
                                        : 'bg-muted text-muted-foreground',
                                ]"
                                >{{
                                    key.is_active ? 'Active' : 'Disabled'
                                }}</span
                            >
                        </div>
                        <div v-if="can.manage" class="flex gap-1">
                            <Button
                                size="sm"
                                variant="ghost"
                                @click="openEdit(key)"
                                >Edit</Button
                            >
                            <Button
                                size="sm"
                                variant="ghost"
                                @click="rotating = key"
                                ><RefreshCw /> Rotate</Button
                            >
                            <Button
                                size="sm"
                                variant="ghost"
                                @click="setActive(key, !key.is_active)"
                                >{{
                                    key.is_active ? 'Disable' : 'Enable'
                                }}</Button
                            >
                        </div>
                    </div>
                    <CopyField
                        :value="key.public_key"
                        label="the token"
                        :muted="!key.is_active"
                    />
                    <div
                        v-if="key.masked"
                        class="mt-2 flex flex-wrap items-center gap-2 text-xs text-muted-foreground"
                    >
                        <p>
                            {{
                                can.manage
                                    ? 'Reveal shows the full server token one time. rustybar asks for your password first.'
                                    : 'Only an owner or an admin can see this server token.'
                            }}
                        </p>
                        <Button
                            v-if="can.manage"
                            size="sm"
                            variant="outline"
                            :aria-label="`Reveal the token ${key.name}`"
                            @click="reveal(key)"
                            ><Eye /> Reveal</Button
                        >
                    </div>
                    <p
                        class="mt-2 flex flex-wrap gap-x-4 gap-y-1 font-mono text-xs text-muted-foreground"
                    >
                        <span
                            >limit
                            {{
                                key.rate_limit_per_minute
                                    ? `${key.rate_limit_per_minute}/min`
                                    : 'none'
                            }}</span
                        >
                        <span :title="formatDateTime(key.last_used_at)"
                            >used
                            {{
                                key.last_used_at
                                    ? timeAgo(key.last_used_at)
                                    : 'never'
                            }}</span
                        >
                    </p>
                </li>
            </ul>
            <p v-if="!rollbarKeys.length" class="text-sm text-muted-foreground">
                No Rollbar tokens.
            </p>
        </section>

        <Dialog v-model:open="createOpen">
            <DialogContent class="sm:max-w-md">
                <DialogHeader>
                    <DialogTitle>{{
                        createForm.kind === 'sentry'
                            ? 'New DSN key'
                            : 'New Rollbar token'
                    }}</DialogTitle>
                    <DialogDescription
                        >A new key does not change the existing
                        keys.</DialogDescription
                    >
                </DialogHeader>
                <form class="grid gap-4" @submit.prevent="create">
                    <div class="grid gap-2">
                        <Label for="key-name">Name</Label>
                        <Input
                            id="key-name"
                            v-model="createForm.name"
                            required
                            maxlength="100"
                        />
                        <InputError :message="createForm.errors.name" />
                    </div>
                    <div
                        v-if="createForm.kind === 'rollbar'"
                        class="grid gap-2"
                    >
                        <Label for="key-scope">Scope</Label>
                        <NativeSelect
                            id="key-scope"
                            v-model="createForm.scope"
                            :options="scopeOptions"
                        />
                        <p class="text-xs text-muted-foreground">
                            Use post_client_item for a browser. Use
                            post_server_item for a server.
                        </p>
                        <InputError :message="createForm.errors.scope" />
                    </div>
                    <div class="grid gap-2">
                        <Label for="key-limit"
                            >Rate limit (events each minute)</Label
                        >
                        <Input
                            id="key-limit"
                            v-model="createForm.rate_limit_per_minute"
                            type="number"
                            min="1"
                            placeholder="No limit"
                        />
                        <InputError
                            :message="createForm.errors.rate_limit_per_minute"
                        />
                    </div>
                    <DialogFooter>
                        <Button
                            type="button"
                            variant="outline"
                            @click="createOpen = false"
                            >Cancel</Button
                        >
                        <Button type="submit" :disabled="createForm.processing"
                            >Create</Button
                        >
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>

        <Dialog
            :open="editing !== null"
            @update:open="(open) => !open && (editing = null)"
        >
            <DialogContent class="sm:max-w-md">
                <DialogHeader>
                    <DialogTitle>Edit the key</DialogTitle>
                    <DialogDescription
                        >The value of the key does not
                        change.</DialogDescription
                    >
                </DialogHeader>
                <form class="grid gap-4" @submit.prevent="saveEdit">
                    <div class="grid gap-2">
                        <Label for="edit-name">Name</Label>
                        <Input
                            id="edit-name"
                            v-model="editForm.name"
                            required
                            maxlength="100"
                        />
                        <InputError :message="editForm.errors.name" />
                    </div>
                    <div class="grid gap-2">
                        <Label for="edit-limit"
                            >Rate limit (events each minute)</Label
                        >
                        <Input
                            id="edit-limit"
                            v-model="editForm.rate_limit_per_minute"
                            type="number"
                            min="1"
                            placeholder="No limit"
                        />
                        <InputError
                            :message="editForm.errors.rate_limit_per_minute"
                        />
                    </div>
                    <DialogFooter>
                        <Button
                            type="button"
                            variant="outline"
                            @click="editing = null"
                            >Cancel</Button
                        >
                        <Button type="submit" :disabled="editForm.processing"
                            >Save</Button
                        >
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>

        <Dialog
            :open="rotating !== null"
            @update:open="(open) => !open && (rotating = null)"
        >
            <DialogContent class="sm:max-w-md">
                <DialogHeader>
                    <DialogTitle>Rotate {{ rotating?.name }}?</DialogTitle>
                    <DialogDescription>
                        The key gets a new value. The old value stops working
                        within 5 seconds. Each SDK that uses it must get the new
                        value.
                    </DialogDescription>
                </DialogHeader>
                <DialogFooter>
                    <Button variant="outline" @click="rotating = null"
                        >Cancel</Button
                    >
                    <Button variant="destructive" @click="rotate"
                        >Rotate the key</Button
                    >
                </DialogFooter>
            </DialogContent>
        </Dialog>
    </div>
</template>
