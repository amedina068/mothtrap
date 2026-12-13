<script setup lang="ts">
import { Head, Link, router } from '@inertiajs/vue3';
import { BellOff, Check, RotateCcw, Search, UserRound, X } from '@lucide/vue';
import { computed, ref, watch } from 'vue';

import EmptyState from '@/components/common/EmptyState.vue';
import NativeSelect from '@/components/common/NativeSelect.vue';
import Pagination from '@/components/common/Pagination.vue';
import LevelBadge from '@/components/issues/LevelBadge.vue';
import Sparkline from '@/components/issues/Sparkline.vue';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { formatCount, formatDateTime, timeAgo } from '@/lib/format';
import {
    bulk as bulkRoute,
    index as issuesIndex,
    show as issueShow,
} from '@/routes/projects/issues';
import { index as keysIndex } from '@/routes/projects/keys';
import type {
    IssueRow,
    IssueStatus,
    Member,
    Page,
    ProjectRef,
} from '@/types/rustybar';

type Filters = {
    status: string;
    level: string;
    environment: string;
    release: string;
    query: string;
    sort: string;
};

const props = defineProps<{
    project: ProjectRef;
    filters: Filters;
    issues: Page<IssueRow>;
    // Deferred props: undefined until the second request loads them.
    issues_total?: number;
    statusCounts?: Record<string, number>;
    filters_options?: { environments: string[]; releases: string[] };
    members?: Member[];
}>();

const form = ref<Filters>({ ...props.filters });
const selected = ref<number[]>([]);
// True from a filter change until the total of the new filters loads.
const totalStale = ref(false);

watch(
    () => props.filters,
    (filters) => {
        form.value = { ...filters };
        selected.value = [];
    },
);

function apply(changes: Partial<Filters> = {}): void {
    const next = { ...form.value, ...changes };
    const query: Record<string, string> = {};

    for (const [key, value] of Object.entries(next)) {
        const isDefault =
            (key === 'status' && value === 'unresolved') ||
            (key === 'sort' && value === 'last_seen');

        if (value && !isDefault) {
            query[key] = value;
        }
    }

    // Only the rows reload. The counts, the options and the members stay,
    // and the total of the new filters loads after the rows.
    totalStale.value = true;
    router.get(
        issuesIndex(props.project.id, { query }).url,
        {},
        {
            only: ['issues', 'filters'],
            preserveState: true,
            preserveScroll: true,
            replace: true,
            onSuccess: () =>
                router.reload({
                    only: ['issues_total'],
                    onSuccess: () => (totalStale.value = false),
                }),
        },
    );
}

let searchTimer: ReturnType<typeof setTimeout> | undefined;

function onSearch(): void {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => apply(), 300);
}

const tabs = computed(() => [
    {
        value: 'unresolved',
        label: 'Unresolved',
        count: props.statusCounts?.unresolved ?? null,
    },
    {
        value: 'resolved',
        label: 'Resolved',
        count: props.statusCounts?.resolved ?? null,
    },
    {
        value: 'muted',
        label: 'Muted',
        count: props.statusCounts?.muted ?? null,
    },
    { value: 'all', label: 'All', count: null },
]);

const levelOptions = [
    { value: '', label: 'All levels' },
    ...['fatal', 'error', 'warning', 'info', 'debug'].map((level) => ({
        value: level,
        label: level,
    })),
];
// While the options load, the select shows only the active value.
function choices(all: string, values: string[] | undefined, active: string) {
    return [
        { value: '', label: values ? all : 'Loading...' },
        ...(values ?? [active])
            .filter(Boolean)
            .map((value) => ({ value, label: value })),
    ];
}

const environmentOptions = computed(() =>
    choices(
        'All environments',
        props.filters_options?.environments,
        props.filters.environment,
    ),
);
const releaseOptions = computed(() =>
    choices(
        'All releases',
        props.filters_options?.releases,
        props.filters.release,
    ),
);
const pageMeta = computed(() => ({
    ...props.issues.meta,
    total: totalStale.value ? null : (props.issues_total ?? null),
}));
const sortOptions = [
    { value: 'last_seen', label: 'Last seen' },
    { value: 'first_seen', label: 'First seen' },
    { value: 'events', label: 'Events' },
    { value: 'users', label: 'Users' },
];

const hasFilters = computed(
    () =>
        !!(
            form.value.level ||
            form.value.environment ||
            form.value.release ||
            form.value.query
        ),
);
const allSelected = computed(
    () =>
        props.issues.data.length > 0 &&
        selected.value.length === props.issues.data.length,
);

function toggleAll(value: boolean | 'indeterminate'): void {
    selected.value =
        value === true ? props.issues.data.map((issue) => issue.id) : [];
}

function toggle(id: number, value: boolean | 'indeterminate'): void {
    selected.value =
        value === true
            ? [...selected.value, id]
            : selected.value.filter((item) => item !== id);
}

type BulkChange = { status: IssueStatus } | { assignee_id: number | null };

function bulk(change: BulkChange): void {
    router.post(
        bulkRoute(props.project.id).url,
        { ids: selected.value, ...change },
        { preserveScroll: true, onSuccess: () => (selected.value = []) },
    );
}

function clearFilters(): void {
    apply({ level: '', environment: '', release: '', query: '' });
}
</script>

<template>
    <Head :title="`Issues - ${project.name}`" />

    <div class="mx-auto flex w-full max-w-7xl flex-col gap-5 px-4 py-6 sm:px-6">
        <header class="flex flex-col gap-1">
            <h1 class="text-xl font-semibold tracking-tight">Issues</h1>
            <p class="text-sm text-muted-foreground">
                The errors of {{ project.name }}, grouped by fingerprint.
            </p>
        </header>

        <nav
            class="-mb-px flex gap-4 overflow-x-auto border-b text-sm"
            aria-label="Issue status"
        >
            <button
                v-for="tab in tabs"
                :key="tab.value"
                type="button"
                :aria-current="
                    filters.status === tab.value ? 'page' : undefined
                "
                :class="[
                    'flex shrink-0 items-center gap-1.5 border-b-2 px-0.5 pb-2 transition-colors',
                    filters.status === tab.value
                        ? 'border-foreground font-medium text-foreground'
                        : 'border-transparent text-muted-foreground hover:text-foreground',
                ]"
                @click="apply({ status: tab.value })"
            >
                {{ tab.label }}
                <span
                    v-if="tab.count !== null"
                    class="rounded-sm bg-muted px-1.5 font-mono text-[11px]"
                    >{{ formatCount(tab.count) }}</span
                >
            </button>
        </nav>

        <div
            class="grid grid-cols-2 gap-2 lg:grid-cols-[minmax(14rem,1fr)_repeat(4,minmax(0,10rem))]"
        >
            <label class="relative col-span-2 lg:col-span-1">
                <span class="sr-only">Search the title and the culprit</span>
                <Search
                    class="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
                />
                <input
                    v-model="form.query"
                    type="search"
                    placeholder="Search the title and the culprit"
                    class="h-9 w-full rounded-md border border-input bg-transparent pr-3 pl-8 text-sm shadow-xs outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 dark:bg-input/30"
                    @input="onSearch"
                    @keydown.enter.prevent="apply()"
                />
            </label>
            <NativeSelect
                v-model="form.level"
                :options="levelOptions"
                label="Level"
                @change="apply()"
            />
            <NativeSelect
                v-model="form.environment"
                :options="environmentOptions"
                :disabled="!filters_options"
                label="Environment"
                @change="apply()"
            />
            <NativeSelect
                v-model="form.release"
                :options="releaseOptions"
                :disabled="!filters_options"
                label="Release"
                @change="apply()"
            />
            <NativeSelect
                v-model="form.sort"
                :options="sortOptions"
                label="Sort by"
                @change="apply()"
            />
        </div>

        <div
            v-if="selected.length"
            class="flex flex-wrap items-center gap-2 rounded-lg border bg-muted/40 px-3 py-2 text-sm"
            role="region"
            aria-label="Bulk actions"
        >
            <span class="mr-1 font-mono text-xs"
                >{{ selected.length }} selected</span
            >
            <Button
                size="sm"
                variant="outline"
                @click="bulk({ status: 'resolved' })"
                ><Check /> Resolve</Button
            >
            <Button
                size="sm"
                variant="outline"
                @click="bulk({ status: 'muted' })"
                ><BellOff /> Mute</Button
            >
            <Button
                size="sm"
                variant="outline"
                @click="bulk({ status: 'unresolved' })"
                ><RotateCcw /> Unresolve</Button
            >
            <DropdownMenu>
                <DropdownMenuTrigger as-child>
                    <Button size="sm" variant="outline"
                        ><UserRound /> Assign</Button
                    >
                </DropdownMenuTrigger>
                <DropdownMenuContent
                    align="start"
                    class="max-h-72 overflow-y-auto"
                >
                    <DropdownMenuItem v-if="!members" disabled
                        >Loading...</DropdownMenuItem
                    >
                    <DropdownMenuItem
                        v-for="member in members ?? []"
                        :key="member.id"
                        @select="bulk({ assignee_id: member.id })"
                    >
                        {{ member.name }}
                    </DropdownMenuItem>
                    <DropdownMenuItem @select="bulk({ assignee_id: null })"
                        >Nobody</DropdownMenuItem
                    >
                </DropdownMenuContent>
            </DropdownMenu>
            <Button
                size="sm"
                variant="ghost"
                class="ml-auto"
                @click="selected = []"
                ><X /> Clear</Button
            >
        </div>

        <div
            v-if="issues.data.length"
            class="overflow-hidden rounded-xl border bg-card shadow-sm"
        >
            <div
                class="hidden grid-cols-[2rem_minmax(0,1fr)_7rem_5rem_5rem_6rem_7rem] items-center gap-3 border-b bg-muted/40 px-3 py-2 text-xs font-medium text-muted-foreground md:grid"
            >
                <Checkbox
                    :model-value="allSelected"
                    aria-label="Select all issues on this page"
                    @update:model-value="toggleAll"
                />
                <span>Issue</span>
                <span>24 hours</span>
                <span class="text-right">Events</span>
                <span class="text-right">Users</span>
                <span>Last seen</span>
                <span>Assignee</span>
            </div>
            <ul class="divide-y">
                <li
                    v-for="issue in issues.data"
                    :key="issue.id"
                    :class="[
                        'grid grid-cols-[2rem_minmax(0,1fr)] items-start gap-x-3 gap-y-2 px-3 py-3 transition-colors hover:bg-muted/40 md:grid-cols-[2rem_minmax(0,1fr)_7rem_5rem_5rem_6rem_7rem] md:items-center',
                        selected.includes(issue.id) ? 'bg-muted/50' : '',
                    ]"
                >
                    <Checkbox
                        class="mt-0.5 md:mt-0"
                        :model-value="selected.includes(issue.id)"
                        :aria-label="`Select ${issue.title}`"
                        @update:model-value="(value) => toggle(issue.id, value)"
                    />
                    <div class="min-w-0">
                        <Link
                            :href="
                                issueShow({
                                    project: project.id,
                                    issue: issue.id,
                                }).url
                            "
                            class="line-clamp-2 text-sm font-medium break-words hover:underline"
                        >
                            {{ issue.title }}
                        </Link>
                        <div
                            class="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1"
                        >
                            <LevelBadge :level="issue.level" />
                            <span
                                v-if="
                                    issue.is_regression &&
                                    issue.status === 'unresolved'
                                "
                                class="rounded-sm border border-red-600/30 bg-red-500/10 px-1.5 text-[11px] font-medium text-red-600 dark:text-red-400"
                                >Regression</span
                            >
                            <span
                                v-if="
                                    filters.status === 'all' &&
                                    issue.status !== 'unresolved'
                                "
                                class="rounded-sm bg-muted px-1.5 text-[11px] text-muted-foreground"
                                >{{ issue.status }}</span
                            >
                            <span
                                v-if="issue.culprit"
                                class="line-clamp-1 min-w-0 font-mono text-xs break-all text-muted-foreground"
                                >{{ issue.culprit }}</span
                            >
                        </div>
                        <p
                            class="mt-1.5 flex flex-wrap gap-x-3 font-mono text-xs text-muted-foreground md:hidden"
                        >
                            <span
                                >{{
                                    formatCount(issue.times_seen)
                                }}
                                events</span
                            >
                            <span
                                >{{ formatCount(issue.users_seen) }} users</span
                            >
                            <span :title="formatDateTime(issue.last_seen)">{{
                                timeAgo(issue.last_seen)
                            }}</span>
                            <span v-if="issue.assignee">{{
                                issue.assignee.name
                            }}</span>
                        </p>
                    </div>
                    <Sparkline
                        class="hidden md:block"
                        :values="issue.sparkline"
                        :width="104"
                        :height="24"
                    />
                    <span
                        class="hidden text-right font-mono text-sm md:block"
                        >{{ formatCount(issue.times_seen) }}</span
                    >
                    <span
                        class="hidden text-right font-mono text-sm text-muted-foreground md:block"
                        >{{ formatCount(issue.users_seen) }}</span
                    >
                    <time
                        class="hidden font-mono text-xs text-muted-foreground md:block"
                        :datetime="issue.last_seen"
                        :title="formatDateTime(issue.last_seen)"
                        >{{ timeAgo(issue.last_seen) }}</time
                    >
                    <span
                        class="hidden min-w-0 text-xs text-muted-foreground md:block"
                    >
                        <span
                            v-if="issue.assignee"
                            class="line-clamp-1 text-foreground"
                            >{{ issue.assignee.name }}</span
                        >
                        <span v-else>—</span>
                    </span>
                </li>
            </ul>
        </div>

        <EmptyState
            v-else-if="hasFilters"
            title="No issue matches these filters."
            description="Change the search or the filters to see more issues."
        >
            <Button variant="outline" size="sm" @click="clearFilters"
                >Clear the filters</Button
            >
        </EmptyState>
        <EmptyState
            v-else-if="filters.status === 'unresolved' && !statusCounts"
            title="No unresolved issues."
        />
        <EmptyState
            v-else-if="
                filters.status === 'unresolved' &&
                (statusCounts?.resolved || statusCounts?.muted)
            "
            title="No unresolved issues."
            description="Each issue of this project is resolved or muted. A new error shows here within seconds."
        />
        <EmptyState
            v-else-if="
                filters.status === 'unresolved' || filters.status === 'all'
            "
            title="No errors yet."
            description="Send an error from your app with the Sentry DSN or the Rollbar token of this project."
        >
            <Button as-child size="sm"
                ><Link :href="keysIndex(project.id).url"
                    >Show the DSN and the tokens</Link
                ></Button
            >
        </EmptyState>
        <EmptyState v-else :title="`No ${filters.status} issues.`" />

        <Pagination :meta="pageMeta" />
    </div>
</template>
