<script setup lang="ts">
import { ChevronRight } from '@lucide/vue';
import { computed, ref } from 'vue';

import KeyValueTable from '@/components/common/KeyValueTable.vue';
import type { ExceptionValue, Frame } from '@/types/rustybar';

const props = defineProps<{
    exceptions: ExceptionValue[];
}>();

const showAll = ref(false);
const opened = ref<Set<string>>(new Set());

const anyInApp = computed(() =>
    props.exceptions.some((exception) =>
        exception.frames.some((frame) => frame.in_app),
    ),
);
const anySystem = computed(() =>
    props.exceptions.some((exception) =>
        exception.frames.some((frame) => !frame.in_app),
    ),
);

// An exception with no in-app frame shows all its frames.
function visibleFrames(
    exception: ExceptionValue,
): { frame: Frame; index: number }[] {
    const all = exception.frames.map((frame, index) => ({ frame, index }));

    if (showAll.value || !exception.frames.some((frame) => frame.in_app)) {
        return all;
    }

    return all.filter((item) => item.frame.in_app);
}

function hiddenCount(exception: ExceptionValue): number {
    return exception.frames.length - visibleFrames(exception).length;
}

function key(exceptionIndex: number, frameIndex: number): string {
    return `${exceptionIndex}:${frameIndex}`;
}

function isOpen(
    exceptionIndex: number,
    frameIndex: number,
    exception: ExceptionValue,
): boolean {
    const id = key(exceptionIndex, frameIndex);

    if (opened.value.has(id)) {
        return true;
    }

    if (opened.value.has('!' + id)) {
        return false;
    }

    // The most recent in-app frame of the raised exception opens by default.
    const first = exception.frames.findIndex((frame) => frame.in_app);

    return exceptionIndex === 0 && frameIndex === Math.max(0, first);
}

function toggle(
    exceptionIndex: number,
    frameIndex: number,
    exception: ExceptionValue,
): void {
    const id = key(exceptionIndex, frameIndex);
    const next = new Set(opened.value);
    const open = isOpen(exceptionIndex, frameIndex, exception);

    next.delete(id);
    next.delete('!' + id);
    next.add(open ? '!' + id : id);
    opened.value = next;
}

function hasDetail(frame: Frame): boolean {
    return (
        frame.context_line !== null ||
        frame.pre_context.length > 0 ||
        (frame.vars !== null && Object.keys(frame.vars).length > 0)
    );
}

function location(frame: Frame): string {
    const file =
        frame.filename ?? frame.abs_path ?? frame.module ?? '<unknown>';

    return frame.lineno
        ? `${file}:${frame.lineno}${frame.colno ? ':' + frame.colno : ''}`
        : file;
}

function lines(
    frame: Frame,
): { number: number | null; text: string; current: boolean }[] {
    const start = frame.lineno ? frame.lineno - frame.pre_context.length : null;
    const result = frame.pre_context.map((text, index) => ({
        number: start === null ? null : start + index,
        text,
        current: false,
    }));

    if (frame.context_line !== null) {
        result.push({
            number: frame.lineno,
            text: frame.context_line,
            current: true,
        });
    }

    frame.post_context.forEach((text, index) =>
        result.push({
            number: frame.lineno ? frame.lineno + index + 1 : null,
            text,
            current: false,
        }),
    );

    return result;
}

function handled(exception: ExceptionValue): boolean | null {
    const value = exception.mechanism?.handled;

    return typeof value === 'boolean' ? value : null;
}
</script>

<template>
    <section
        class="min-w-0 rounded-xl border bg-card shadow-sm"
        aria-labelledby="stack-trace-title"
    >
        <header
            class="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-3"
        >
            <h2 id="stack-trace-title" class="text-sm font-medium">
                {{
                    exceptions.length > 1
                        ? `Exception chain (${exceptions.length})`
                        : 'Stack trace'
                }}
            </h2>
            <div
                v-if="anyInApp && anySystem"
                class="inline-flex rounded-md border p-0.5 text-xs"
                role="group"
                aria-label="Frames"
            >
                <button
                    type="button"
                    :aria-pressed="!showAll"
                    :class="[
                        'rounded-sm px-2 py-0.5',
                        !showAll
                            ? 'bg-muted text-foreground'
                            : 'text-muted-foreground hover:text-foreground',
                    ]"
                    @click="showAll = false"
                >
                    App frames
                </button>
                <button
                    type="button"
                    :aria-pressed="showAll"
                    :class="[
                        'rounded-sm px-2 py-0.5',
                        showAll
                            ? 'bg-muted text-foreground'
                            : 'text-muted-foreground hover:text-foreground',
                    ]"
                    @click="showAll = true"
                >
                    All frames
                </button>
            </div>
        </header>

        <p
            v-if="!exceptions.length"
            class="px-4 py-6 text-sm text-muted-foreground"
        >
            This event has no stack trace.
        </p>

        <div
            v-for="(exception, exceptionIndex) in exceptions"
            :key="exceptionIndex"
            class="border-b last:border-b-0"
        >
            <div class="px-4 pt-4 pb-3">
                <p
                    v-if="exceptionIndex > 0"
                    class="mb-1 text-xs text-muted-foreground"
                >
                    The exception above was caused by:
                </p>
                <div class="flex flex-wrap items-baseline gap-x-2 gap-y-1">
                    <h3
                        v-if="exception.type"
                        class="font-mono text-sm font-semibold break-all"
                    >
                        {{ exception.type }}
                    </h3>
                    <span
                        v-if="handled(exception) === false"
                        class="rounded-sm border border-red-600/30 bg-red-500/10 px-1.5 text-[11px] font-medium text-red-600 dark:text-red-400"
                        >Unhandled</span
                    >
                    <span
                        v-else-if="handled(exception) === true"
                        class="rounded-sm border px-1.5 text-[11px] font-medium text-muted-foreground"
                        >Handled</span
                    >
                </div>
                <p
                    v-if="exception.value"
                    class="mt-1 text-sm break-words whitespace-pre-wrap"
                >
                    {{ exception.value }}
                </p>
            </div>

            <ol
                v-if="exception.frames.length"
                class="mx-4 mb-4 overflow-hidden rounded-lg border"
            >
                <li
                    v-for="{ frame, index } in visibleFrames(exception)"
                    :key="index"
                    class="border-b last:border-b-0"
                >
                    <button
                        type="button"
                        :disabled="!hasDetail(frame)"
                        :aria-expanded="
                            hasDetail(frame)
                                ? isOpen(exceptionIndex, index, exception)
                                : undefined
                        "
                        :class="[
                            'flex w-full items-start gap-2 px-3 py-2 text-left text-[13px] transition-colors',
                            frame.in_app
                                ? 'bg-card'
                                : 'bg-muted/30 text-muted-foreground',
                            hasDetail(frame)
                                ? 'hover:bg-muted/60'
                                : 'cursor-default',
                        ]"
                        @click="toggle(exceptionIndex, index, exception)"
                    >
                        <ChevronRight
                            :class="[
                                'mt-0.5 size-3.5 shrink-0 transition-transform',
                                hasDetail(frame) ? '' : 'opacity-0',
                                isOpen(exceptionIndex, index, exception) &&
                                hasDetail(frame)
                                    ? 'rotate-90'
                                    : '',
                            ]"
                        />
                        <span class="min-w-0 flex-1">
                            <span
                                :class="[
                                    'block font-mono break-all',
                                    frame.in_app
                                        ? 'font-semibold text-foreground'
                                        : '',
                                ]"
                                >{{
                                    frame.function ?? 'anonymous function'
                                }}</span
                            >
                            <span
                                class="block font-mono text-xs break-all text-muted-foreground"
                                >{{ location(frame) }}</span
                            >
                        </span>
                        <span
                            v-if="frame.in_app"
                            class="shrink-0 rounded-sm border px-1.5 text-[11px] font-medium text-foreground"
                            >app</span
                        >
                    </button>
                    <div
                        v-if="
                            hasDetail(frame) &&
                            isOpen(exceptionIndex, index, exception)
                        "
                        class="border-t bg-muted/20"
                    >
                        <div
                            v-if="
                                frame.context_line !== null ||
                                frame.pre_context.length
                            "
                            class="overflow-x-auto py-2 font-mono text-[12.5px] leading-5"
                            role="figure"
                            :aria-label="`Source of ${location(frame)}`"
                        >
                            <div
                                v-for="(line, lineIndex) in lines(frame)"
                                :key="lineIndex"
                                :class="[
                                    'grid w-max min-w-full grid-cols-[3.5rem_1fr] pr-4',
                                    line.current
                                        ? 'bg-red-500/10 text-foreground'
                                        : 'text-muted-foreground',
                                ]"
                            >
                                <span
                                    :class="[
                                        'border-r-2 pr-3 text-right select-none',
                                        line.current
                                            ? 'border-red-500/70 font-semibold text-red-700 dark:text-red-400'
                                            : 'border-transparent',
                                    ]"
                                    >{{ line.number ?? '' }}</span
                                >
                                <span class="pl-3 whitespace-pre">{{
                                    line.text || ' '
                                }}</span>
                            </div>
                        </div>
                        <div
                            v-if="frame.vars && Object.keys(frame.vars).length"
                            class="border-t px-3 py-2"
                        >
                            <p
                                class="mb-1 text-xs font-medium text-muted-foreground"
                            >
                                Local variables
                            </p>
                            <KeyValueTable :data="frame.vars" />
                        </div>
                    </div>
                </li>
                <li v-if="hiddenCount(exception) > 0" class="bg-muted/30">
                    <button
                        type="button"
                        class="w-full px-3 py-1.5 text-left text-xs text-muted-foreground hover:text-foreground"
                        @click="showAll = true"
                    >
                        Show {{ hiddenCount(exception) }} more
                        {{ hiddenCount(exception) === 1 ? 'frame' : 'frames' }}
                        from libraries
                    </button>
                </li>
            </ol>
        </div>
    </section>
</template>
