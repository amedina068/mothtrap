<script setup lang="ts">
import { Head, Link } from '@inertiajs/vue3';

import EmptyState from '@/components/common/EmptyState.vue';
import PageHeader from '@/components/common/PageHeader.vue';
import Pagination from '@/components/common/Pagination.vue';
import { formatCount, formatDateTime, timeAgo } from '@/lib/format';
import { index as issuesIndex } from '@/routes/projects/issues';
import type { Page, ProjectRef } from '@/types/rustybar';

type ReleaseRow = {
    id: number;
    version: string;
    released_at: string | null;
    created_at: string | null;
    first_event: string | null;
    last_event: string | null;
    events: number;
    new_issues: number;
};

defineProps<{
    project: ProjectRef;
    releases: Page<ReleaseRow>;
}>();
</script>

<template>
    <Head :title="`Releases - ${project.name}`" />

    <div class="mx-auto flex w-full max-w-6xl flex-col gap-6 px-4 py-6 sm:px-6">
        <PageHeader
            title="Releases"
            description="rustybar adds a release when an event names a new version. The counts include the stored events only."
        />

        <div
            v-if="releases.data.length"
            class="overflow-x-auto rounded-xl border bg-card shadow-sm"
        >
            <table class="w-full text-sm">
                <thead
                    class="border-b bg-muted/40 text-left text-xs text-muted-foreground"
                >
                    <tr>
                        <th scope="col" class="px-4 py-2 font-medium">
                            Version
                        </th>
                        <th
                            scope="col"
                            class="hidden px-4 py-2 font-medium sm:table-cell"
                        >
                            First event
                        </th>
                        <th scope="col" class="px-4 py-2 font-medium">
                            Last event
                        </th>
                        <th
                            scope="col"
                            class="hidden px-4 py-2 text-right font-medium sm:table-cell"
                        >
                            Events
                        </th>
                        <th
                            scope="col"
                            class="px-4 py-2 text-right font-medium"
                        >
                            New issues
                        </th>
                    </tr>
                </thead>
                <tbody class="divide-y">
                    <tr
                        v-for="release in releases.data"
                        :key="release.id"
                        class="hover:bg-muted/40"
                    >
                        <td class="px-4 py-2.5">
                            <Link
                                :href="
                                    issuesIndex(project.id, {
                                        query: {
                                            release: release.version,
                                            status: 'all',
                                        },
                                    }).url
                                "
                                class="font-mono text-[13px] break-all hover:underline"
                                >{{ release.version }}</Link
                            >
                        </td>
                        <td
                            class="hidden px-4 py-2.5 font-mono text-xs text-muted-foreground sm:table-cell"
                            :title="formatDateTime(release.first_event)"
                        >
                            {{
                                release.first_event
                                    ? timeAgo(release.first_event)
                                    : '—'
                            }}
                        </td>
                        <td
                            class="px-4 py-2.5 font-mono text-xs text-muted-foreground"
                            :title="formatDateTime(release.last_event)"
                        >
                            {{
                                release.last_event
                                    ? timeAgo(release.last_event)
                                    : '—'
                            }}
                        </td>
                        <td
                            class="hidden px-4 py-2.5 text-right font-mono sm:table-cell"
                        >
                            {{ formatCount(release.events) }}
                        </td>
                        <td class="px-4 py-2.5 text-right font-mono">
                            <span
                                :class="
                                    release.new_issues > 0
                                        ? 'text-red-600 dark:text-red-400'
                                        : 'text-muted-foreground'
                                "
                                >{{ formatCount(release.new_issues) }}</span
                            >
                        </td>
                    </tr>
                </tbody>
            </table>
        </div>
        <EmptyState
            v-else
            title="No releases yet."
            description="Set the release option of the SDK, for example the git commit or the version of your app. Each new version shows here."
        />

        <Pagination :meta="releases.meta" />
    </div>
</template>
