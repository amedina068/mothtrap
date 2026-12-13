<script setup lang="ts">
import { Link, usePage } from '@inertiajs/vue3';
import { ChevronLeft, ChevronRight } from '@lucide/vue';
import { computed } from 'vue';

import { formatNumber } from '@/lib/format';
import type { PageMeta } from '@/types/rustybar';

const props = withDefaults(
    defineProps<{
        meta: PageMeta;
        /** The query parameter that carries the cursor. */
        param?: string;
    }>(),
    { param: 'page' },
);

const page = usePage();

/** The current URL with the cursor in `param`. The filters stay. */
function href(cursor: string | null): string | null {
    if (cursor === null) {
        return null;
    }

    const url = new URL(page.url, 'http://localhost');
    url.searchParams.set(props.param, cursor);

    return url.pathname + url.search;
}

const prevHref = computed(() => href(props.meta.prev_cursor));
const nextHref = computed(() => href(props.meta.next_cursor));

const linkClass =
    'inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs';
</script>

<template>
    <nav
        v-if="prevHref || nextHref"
        class="flex items-center justify-between gap-3 text-sm"
        aria-label="Pages"
    >
        <p class="font-mono text-xs text-muted-foreground">
            <template v-if="meta.total !== null">
                <template v-if="meta.from"
                    >{{ formatNumber(meta.from) }}-{{
                        formatNumber(meta.to ?? 0)
                    }}
                    of </template
                >{{ formatNumber(meta.total) }}
            </template>
        </p>
        <div class="flex gap-1">
            <Link
                v-if="prevHref"
                :href="prevHref"
                :class="[linkClass, 'hover:bg-accent']"
            >
                <ChevronLeft class="size-3.5" /> Previous
            </Link>
            <span
                v-else
                :class="[linkClass, 'opacity-40']"
                aria-disabled="true"
            >
                <ChevronLeft class="size-3.5" /> Previous
            </span>
            <Link
                v-if="nextHref"
                :href="nextHref"
                :class="[linkClass, 'hover:bg-accent']"
            >
                Next <ChevronRight class="size-3.5" />
            </Link>
            <span
                v-else
                :class="[linkClass, 'opacity-40']"
                aria-disabled="true"
            >
                Next <ChevronRight class="size-3.5" />
            </span>
        </div>
    </nav>
</template>
