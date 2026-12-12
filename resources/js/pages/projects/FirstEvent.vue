<script setup lang="ts">
import { Head, Link, useForm, usePoll } from '@inertiajs/vue3';
import { CircleCheck } from '@lucide/vue';
import { computed, watch } from 'vue';

import CodeBlock from '@/components/setup/CodeBlock.vue';
import SdkSnippetTabs from '@/components/setup/SdkSnippetTabs.vue';
import SecretField from '@/components/setup/SecretField.vue';
import { Button } from '@/components/ui/button';
import { index as keysIndex, store as storeKey } from '@/routes/projects/keys';
import type {
    FirstEvent,
    ProjectConnection,
    SdkGroup,
    TestEvent,
} from '@/types/sdk-snippets';

const props = defineProps<{
    project: { id: number; name: string };
    connection: ProjectConnection;
    snippets: { groups: SdkGroup[]; test_event: TestEvent };
    firstEvent: FirstEvent | null;
    // Null when the project has no active post_client_item token.
    client_token: string | null;
    can: { manageKeys: boolean };
}>();

const browserTokenForm = useForm({
    name: 'Browser token',
    kind: 'rollbar',
    scope: 'post_client_item',
});

function createBrowserToken(): void {
    browserTokenForm.submit(storeKey(props.project.id), {
        preserveScroll: true,
    });
}

const POLL_SECONDS = 3;

const { stop } = usePoll(
    POLL_SECONDS * 1000,
    { only: ['firstEvent'] },
    { autoStart: props.firstEvent === null },
);

watch(
    () => props.firstEvent,
    (event) => {
        if (event !== null) {
            stop();
        }
    },
);

const receivedAt = computed(() => {
    if (!props.firstEvent) {
        return '';
    }

    // The database stores UTC text without a zone: "2026-12-11 10:00:00".
    const date = new Date(`${props.firstEvent.received_at.replace(' ', 'T')}Z`);

    return Number.isNaN(date.getTime())
        ? props.firstEvent.received_at
        : date.toLocaleString();
});
</script>

<template>
    <Head :title="`Send the first event to ${project.name}`" />

    <div class="mx-auto flex w-full max-w-4xl flex-col gap-8 px-4 py-8">
        <header class="flex flex-col gap-1">
            <p class="font-mono text-xs text-muted-foreground">
                {{ project.name }}
            </p>
            <h1 class="text-2xl font-semibold tracking-tight">
                Send the first event
            </h1>
            <p class="max-w-2xl text-sm text-muted-foreground">
                rustybar accepts the official Sentry and Rollbar SDKs. Install
                an SDK in your app and set the DSN or the Rollbar endpoint. This
                page shows the event when it arrives.
            </p>
        </header>

        <section
            v-if="firstEvent"
            class="flex flex-col gap-3 rounded-xl border border-emerald-600/30 bg-emerald-500/10 p-5 sm:flex-row sm:items-center"
            role="status"
            data-test="first-event-received"
        >
            <CircleCheck
                class="size-6 shrink-0 text-emerald-600 dark:text-emerald-400"
            />
            <div class="min-w-0 flex-1">
                <p class="font-semibold">First event received</p>
                <p class="truncate text-sm text-muted-foreground">
                    <span class="font-mono">{{ firstEvent.title }}</span>
                    · {{ receivedAt }}
                </p>
            </div>
            <Button as-child>
                <Link :href="firstEvent.issue_url" data-test="open-issue"
                    >Open the issue</Link
                >
            </Button>
        </section>

        <section
            v-else
            class="flex items-center gap-3 rounded-xl border border-dashed p-5"
            role="status"
            aria-live="polite"
            data-test="first-event-waiting"
        >
            <span class="relative flex size-2.5 shrink-0" aria-hidden="true">
                <span
                    class="absolute inline-flex size-full animate-ping rounded-full bg-amber-500 opacity-60 motion-reduce:animate-none"
                />
                <span
                    class="relative inline-flex size-2.5 rounded-full bg-amber-500"
                />
            </span>
            <div class="min-w-0 flex-1">
                <p class="font-medium">Waiting for the first event</p>
                <p class="text-sm text-muted-foreground">
                    The page checks every {{ POLL_SECONDS }} seconds. You can
                    leave the page open while you install the SDK.
                </p>
            </div>
        </section>

        <section class="grid gap-4 rounded-xl border p-5">
            <div>
                <h2 class="font-semibold">Connection details</h2>
                <p class="text-sm text-muted-foreground">
                    A Sentry SDK needs the DSN. A Rollbar SDK needs a token and
                    the endpoint. A browser app uses the browser token.
                </p>
            </div>
            <SecretField
                label="Sentry DSN"
                :value="connection.dsn"
                missing="This project has no active Sentry key."
            />
            <div
                v-if="client_token === null"
                class="grid gap-1.5"
                data-test="browser-token-missing"
            >
                <div class="flex items-baseline justify-between gap-3">
                    <span class="text-sm font-medium"
                        >Rollbar browser token</span
                    >
                    <span class="text-xs text-muted-foreground"
                        >post_client_item</span
                    >
                </div>
                <div
                    class="flex flex-col gap-3 rounded-lg border border-dashed px-3 py-2 sm:flex-row sm:items-center sm:justify-between"
                >
                    <p class="text-sm text-muted-foreground">
                        This project has no browser token. The browser snippet
                        shows a placeholder.
                        <template v-if="!can.manageKeys">
                            An owner or an admin can create one.
                        </template>
                    </p>
                    <Button
                        v-if="can.manageKeys"
                        size="sm"
                        :disabled="browserTokenForm.processing"
                        data-test="create-browser-token"
                        @click="createBrowserToken"
                        >Create browser token</Button
                    >
                </div>
            </div>
            <SecretField
                v-else
                label="Rollbar browser token"
                hint="post_client_item. rollbar.js"
                :value="client_token"
            />
            <div class="grid gap-1.5" data-test="server-token-note">
                <div class="flex items-baseline justify-between gap-3">
                    <span class="text-sm font-medium"
                        >Rollbar server token</span
                    >
                    <span class="text-xs text-muted-foreground"
                        >post_server_item. rollbar-php, pyrollbar</span
                    >
                </div>
                <p
                    class="rounded-lg border border-dashed px-3 py-2 text-sm text-muted-foreground"
                >
                    The server snippets show a placeholder. Copy the server
                    token on the
                    <Link
                        :href="keysIndex(project.id)"
                        class="font-medium text-foreground underline underline-offset-4"
                        >keys page</Link
                    >.
                    <template v-if="!can.manageKeys">
                        Only an owner or an admin can see it.
                    </template>
                </p>
            </div>
            <div class="grid gap-4 md:grid-cols-2">
                <SecretField
                    label="Rollbar endpoint"
                    hint="rollbar-php, pyrollbar"
                    :value="connection.rollbar.endpoint"
                />
                <SecretField
                    label="Rollbar item URL"
                    hint="rollbar.js"
                    :value="connection.rollbar.item_url"
                />
            </div>
        </section>

        <section class="grid gap-4 rounded-xl border p-5">
            <div>
                <h2 class="font-semibold">{{ snippets.test_event.title }}</h2>
                <p class="text-sm text-muted-foreground">
                    {{ snippets.test_event.description }} Run it in a terminal
                    that can reach this server.
                </p>
            </div>
            <CodeBlock
                :code="snippets.test_event.code"
                :language="snippets.test_event.language"
                data-test="test-event-command"
            />
        </section>

        <section class="grid gap-4 rounded-xl border p-5">
            <div>
                <h2 class="font-semibold">Install an SDK</h2>
                <p class="text-sm text-muted-foreground">
                    The snippets below use the values of this project.
                </p>
            </div>
            <SdkSnippetTabs :groups="snippets.groups" />
        </section>
    </div>
</template>
