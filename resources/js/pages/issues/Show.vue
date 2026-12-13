<script setup lang="ts">
import { Head, Link } from '@inertiajs/vue3';
import {
    ChevronLeft,
    ChevronRight,
    ChevronsLeft,
    ChevronsRight,
} from '@lucide/vue';
import { computed } from 'vue';

import CopyButton from '@/components/common/CopyButton.vue';
import KeyValueTable from '@/components/common/KeyValueTable.vue';
import Panel from '@/components/common/Panel.vue';
import ActivityFeed from '@/components/issues/ActivityFeed.vue';
import BreadcrumbTimeline from '@/components/issues/BreadcrumbTimeline.vue';
import EventChart from '@/components/issues/EventChart.vue';
import IssueActions from '@/components/issues/IssueActions.vue';
import LaravelPanel from '@/components/issues/LaravelPanel.vue';
import LevelBadge from '@/components/issues/LevelBadge.vue';
import StackTrace from '@/components/issues/StackTrace.vue';
import StatusBadge from '@/components/issues/StatusBadge.vue';
import TagSummary from '@/components/issues/TagSummary.vue';
import {
    formatBytes,
    formatDateTime,
    formatNumber,
    timeAgo,
} from '@/lib/format';
import {
    index as issuesIndex,
    show as issueShow,
} from '@/routes/projects/issues';
import type {
    ActivityItem,
    ChartPoint,
    IssueDetail,
    Member,
    ProjectRef,
} from '@/types/rustybar';

const props = defineProps<{
    project: ProjectRef;
    detail: IssueDetail;
    chart: { hours: ChartPoint[]; days: ChartPoint[] };
    activity: ActivityItem[];
    members: Member[];
    can: { update: boolean };
}>();

const issue = computed(() => props.detail.issue);
const event = computed(() => props.detail.event);

function eventUrl(eventId: string | null): string | null {
    return eventId
        ? issueShow(
              { project: props.project.id, issue: issue.value.id },
              { query: { event: eventId } },
          ).url
        : null;
}

const navigation = computed(() => {
    const nav = props.detail.navigation;

    return [
        {
            label: 'Oldest event',
            icon: ChevronsLeft,
            href: nav && nav.older ? eventUrl(nav.oldest) : null,
        },
        {
            label: 'Older event',
            icon: ChevronLeft,
            href: eventUrl(nav?.older ?? null),
        },
        {
            label: 'Newer event',
            icon: ChevronRight,
            href: eventUrl(nav?.newer ?? null),
        },
        {
            label: 'Latest event',
            icon: ChevronsRight,
            href: nav && nav.newer ? eventUrl(nav.latest) : null,
        },
    ];
});

const contexts = computed(() => {
    const preferred = ['os', 'runtime', 'browser', 'device'];
    const entries = Object.entries(props.detail.contexts ?? {});

    return entries.sort(([a], [b]) => {
        const ia = preferred.indexOf(a) === -1 ? 99 : preferred.indexOf(a);
        const ib = preferred.indexOf(b) === -1 ? 99 : preferred.indexOf(b);

        return ia - ib || a.localeCompare(b);
    });
});

function contextTitle(name: string): string {
    const titles: Record<string, string> = {
        os: 'Operating system',
        runtime: 'Runtime',
        browser: 'Browser',
        device: 'Device',
        trace: 'Trace',
    };

    return titles[name] ?? name.charAt(0).toUpperCase() + name.slice(1);
}

const requestTitle = computed(() => {
    const request = props.detail.request;

    return request
        ? [request.method, request.url].filter(Boolean).join(' ')
        : '';
});

const showMessage = computed(() => !!event.value?.message);
</script>

<template>
    <Head :title="issue.title" />

    <div class="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6">
        <header class="flex flex-col gap-4">
            <Link
                :href="issuesIndex(project.id).url"
                class="inline-flex w-fit items-center gap-1 text-sm text-muted-foreground hover:text-foreground"
            >
                <ChevronLeft class="size-4" /> Issues of {{ project.name }}
            </Link>
            <div
                class="flex flex-col gap-4 xl:flex-row xl:items-start xl:justify-between"
            >
                <div class="min-w-0">
                    <div class="flex flex-wrap items-center gap-2">
                        <LevelBadge :level="issue.level" />
                        <StatusBadge
                            :status="issue.status"
                            :regression="issue.is_regression"
                        />
                        <span
                            v-if="issue.status === 'muted' && issue.muted_until"
                            class="text-xs text-muted-foreground"
                        >
                            until {{ formatDateTime(issue.muted_until) }}
                        </span>
                        <span
                            v-if="
                                issue.status === 'resolved' &&
                                issue.resolved_in_release
                            "
                            class="text-xs text-muted-foreground"
                        >
                            in
                            <span class="font-mono">{{
                                issue.resolved_in_release
                            }}</span>
                        </span>
                    </div>
                    <h1
                        class="mt-2 text-lg leading-snug font-semibold break-words sm:text-xl"
                    >
                        {{ issue.title }}
                    </h1>
                    <p
                        v-if="issue.culprit"
                        class="mt-1 font-mono text-[13px] break-all text-muted-foreground"
                    >
                        {{ issue.culprit }}
                    </p>
                </div>
                <IssueActions
                    class="shrink-0"
                    :issue="issue"
                    :project-id="project.id"
                    :members="members"
                    :disabled="!can.update"
                />
            </div>

            <dl
                class="grid grid-cols-2 gap-px overflow-hidden rounded-xl border bg-border text-sm sm:grid-cols-4"
            >
                <div class="bg-card px-4 py-3">
                    <dt class="text-xs text-muted-foreground">Events</dt>
                    <dd class="font-mono text-base font-semibold">
                        {{ formatNumber(issue.times_seen) }}
                    </dd>
                </div>
                <div class="bg-card px-4 py-3">
                    <dt class="text-xs text-muted-foreground">Users</dt>
                    <dd class="font-mono text-base font-semibold">
                        {{ formatNumber(issue.users_seen) }}
                    </dd>
                </div>
                <div class="bg-card px-4 py-3">
                    <dt class="text-xs text-muted-foreground">First seen</dt>
                    <dd
                        class="font-mono"
                        :title="formatDateTime(issue.first_seen)"
                    >
                        {{ timeAgo(issue.first_seen) }}
                        <span
                            v-if="issue.first_release"
                            class="block text-xs break-all text-muted-foreground"
                            >{{ issue.first_release }}</span
                        >
                    </dd>
                </div>
                <div class="bg-card px-4 py-3">
                    <dt class="text-xs text-muted-foreground">Last seen</dt>
                    <dd
                        class="font-mono"
                        :title="formatDateTime(issue.last_seen)"
                    >
                        {{ timeAgo(issue.last_seen) }}
                        <span
                            v-if="issue.last_release"
                            class="block text-xs break-all text-muted-foreground"
                            >{{ issue.last_release }}</span
                        >
                    </dd>
                </div>
            </dl>
        </header>

        <div class="grid min-w-0 gap-6 lg:grid-cols-[minmax(0,1fr)_20rem]">
            <div class="flex min-w-0 flex-col gap-6">
                <nav
                    v-if="event"
                    class="flex flex-col gap-3 rounded-xl border bg-card px-4 py-3 shadow-sm sm:flex-row sm:items-center sm:justify-between"
                    aria-label="Events of the issue"
                >
                    <div class="min-w-0 text-sm">
                        <div class="flex items-center gap-1">
                            <span class="text-muted-foreground">Event</span>
                            <code class="font-mono text-[13px] break-all">{{
                                event.event_id
                            }}</code>
                            <CopyButton
                                :value="event.event_id"
                                label="Copy the event id"
                            />
                        </div>
                        <p class="font-mono text-xs text-muted-foreground">
                            <span :title="formatDateTime(event.received_at)">{{
                                formatDateTime(event.received_at)
                            }}</span>
                            <template v-if="event.environment">
                                / {{ event.environment }}</template
                            >
                            <template v-if="event.release">
                                / {{ event.release }}</template
                            >
                            / {{ formatBytes(event.payload_size) }}
                        </p>
                    </div>
                    <div class="flex shrink-0 gap-1">
                        <template v-for="item in navigation" :key="item.label">
                            <Link
                                v-if="item.href"
                                :href="item.href"
                                preserve-scroll
                                class="inline-flex size-8 items-center justify-center rounded-md border hover:bg-accent"
                                :aria-label="item.label"
                                :title="item.label"
                            >
                                <component :is="item.icon" class="size-4" />
                            </Link>
                            <span
                                v-else
                                class="inline-flex size-8 items-center justify-center rounded-md border opacity-40"
                                :aria-label="item.label"
                                aria-disabled="true"
                            >
                                <component :is="item.icon" class="size-4" />
                            </span>
                        </template>
                    </div>
                </nav>
                <div
                    v-else
                    class="rounded-xl border border-dashed px-4 py-6 text-sm text-muted-foreground"
                >
                    No stored event. The retention job deleted the events of
                    this issue. The counts and the chart stay.
                </div>

                <LaravelPanel
                    v-if="detail.laravel?.kind"
                    :laravel="detail.laravel"
                />

                <Panel v-if="showMessage" title="Message">
                    <p
                        class="font-mono text-[13px] break-words whitespace-pre-wrap"
                    >
                        {{ event?.message }}
                    </p>
                    <p
                        v-if="
                            event?.message_template &&
                            event.message_template !== event.message
                        "
                        class="mt-2 text-xs text-muted-foreground"
                    >
                        Template:
                        <code class="font-mono">{{
                            event.message_template
                        }}</code>
                    </p>
                </Panel>

                <StackTrace
                    v-if="detail.exceptions.length || !showMessage"
                    :exceptions="detail.exceptions"
                />

                <BreadcrumbTimeline
                    v-if="event && detail.breadcrumbs.length"
                    :breadcrumbs="detail.breadcrumbs"
                    :event-time="event.occurred_at ?? event.received_at"
                />

                <Panel
                    v-if="detail.request"
                    title="Request"
                    :description="requestTitle"
                >
                    <div class="flex flex-col gap-4">
                        <div v-if="detail.request.query.length">
                            <h3
                                class="mb-1 text-xs font-medium text-muted-foreground"
                            >
                                Query
                            </h3>
                            <KeyValueTable :data="detail.request.query" />
                        </div>
                        <div v-if="Object.keys(detail.request.headers).length">
                            <h3
                                class="mb-1 text-xs font-medium text-muted-foreground"
                            >
                                Headers
                            </h3>
                            <KeyValueTable :data="detail.request.headers" />
                        </div>
                        <div v-if="Object.keys(detail.request.cookies).length">
                            <h3
                                class="mb-1 text-xs font-medium text-muted-foreground"
                            >
                                Cookies
                            </h3>
                            <KeyValueTable :data="detail.request.cookies" />
                        </div>
                        <div
                            v-if="
                                detail.request.data !== null &&
                                detail.request.data !== undefined
                            "
                        >
                            <h3
                                class="mb-1 text-xs font-medium text-muted-foreground"
                            >
                                Body
                            </h3>
                            <KeyValueTable
                                v-if="
                                    typeof detail.request.data === 'object' &&
                                    !Array.isArray(detail.request.data)
                                "
                                :data="
                                    detail.request.data as Record<
                                        string,
                                        unknown
                                    >
                                "
                            />
                            <pre
                                v-else
                                class="overflow-x-auto rounded-md bg-muted/50 p-2 font-mono text-xs"
                                >{{
                                    typeof detail.request.data === 'string'
                                        ? detail.request.data
                                        : JSON.stringify(
                                              detail.request.data,
                                              null,
                                              2,
                                          )
                                }}</pre>
                        </div>
                        <div v-if="Object.keys(detail.request.env).length">
                            <h3
                                class="mb-1 text-xs font-medium text-muted-foreground"
                            >
                                Environment
                            </h3>
                            <KeyValueTable :data="detail.request.env" />
                        </div>
                    </div>
                </Panel>

                <div class="grid items-start gap-6 2xl:grid-cols-2">
                    <Panel v-if="detail.user" title="User">
                        <KeyValueTable :data="detail.user" />
                    </Panel>
                    <Panel
                        v-for="[name, context] in contexts"
                        :key="name"
                        :title="contextTitle(name)"
                    >
                        <KeyValueTable :data="context" />
                    </Panel>
                </div>

                <Panel
                    v-if="event?.extra && Object.keys(event.extra).length"
                    title="Additional data"
                >
                    <KeyValueTable :data="event.extra" />
                </Panel>

                <Panel v-if="event" title="Event">
                    <KeyValueTable
                        :data="
                            [
                                ['platform', event.platform],
                                ['level', event.level],
                                ['transaction', event.transaction],
                                ['server_name', event.server_name],
                                ['logger', event.logger],
                                ['occurred_at', event.occurred_at],
                                ['received_at', event.received_at],
                                ['fingerprint', event.fingerprint],
                                [
                                    'sdk',
                                    event.sdk
                                        ? [event.sdk.name, event.sdk.version]
                                              .filter(Boolean)
                                              .join(' ')
                                        : null,
                                ],
                                [
                                    'source',
                                    event.source
                                        ? [
                                              event.source.protocol,
                                              event.source.endpoint,
                                          ]
                                              .filter(Boolean)
                                              .join(' / ')
                                        : null,
                                ],
                            ].filter(
                                ([, value]) =>
                                    value !== null && value !== undefined,
                            ) as [string, unknown][]
                        "
                    />
                </Panel>
            </div>

            <aside class="flex min-w-0 flex-col gap-6">
                <EventChart :hours="chart.hours" :days="chart.days" />
                <TagSummary :tags="detail.tags" />
                <ActivityFeed
                    :activity="activity"
                    :project-id="project.id"
                    :issue-id="issue.id"
                    :can-comment="can.update"
                />
            </aside>
        </div>
    </div>
</template>
