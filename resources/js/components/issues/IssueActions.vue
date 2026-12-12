<script setup lang="ts">
import { router } from '@inertiajs/vue3';
import { BellOff, Check, ChevronDown, RotateCcw, UserRound } from '@lucide/vue';
import { ref } from 'vue';

import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
    assign as assignRoute,
    status as statusRoute,
} from '@/routes/projects/issues';
import type { IssueSummary, Member } from '@/types/rustybar';

const props = defineProps<{
    issue: IssueSummary;
    projectId: number;
    members: Member[];
    disabled?: boolean;
}>();

const busy = ref(false);
const customMute = ref(false);
const muteUntil = ref('');

type StatusChange =
    | { status: 'resolved'; in_next_release?: true }
    | { status: 'unresolved' }
    | { status: 'muted'; muted_until?: string };

function setStatus(change: StatusChange): void {
    router.post(
        statusRoute({ project: props.projectId, issue: props.issue.id }).url,
        change,
        {
            preserveScroll: true,
            onStart: () => (busy.value = true),
            onFinish: () => (busy.value = false),
        },
    );
}

function muteFor(hours: number | null): void {
    setStatus(
        hours === null
            ? { status: 'muted' }
            : {
                  status: 'muted',
                  muted_until: new Date(
                      Date.now() + hours * 3600 * 1000,
                  ).toISOString(),
              },
    );
}

function muteUntilDate(): void {
    if (!muteUntil.value) {
        return;
    }

    customMute.value = false;
    setStatus({
        status: 'muted',
        muted_until: new Date(muteUntil.value).toISOString(),
    });
}

function assign(id: number | null): void {
    router.post(
        assignRoute({ project: props.projectId, issue: props.issue.id }).url,
        { assignee_id: id },
        { preserveScroll: true },
    );
}
</script>

<template>
    <div class="flex flex-wrap items-center gap-2">
        <template v-if="issue.status === 'unresolved'">
            <div class="inline-flex">
                <Button
                    size="sm"
                    class="rounded-r-none"
                    :disabled="disabled || busy"
                    @click="setStatus({ status: 'resolved' })"
                >
                    <Check /> Resolve
                </Button>
                <DropdownMenu>
                    <DropdownMenuTrigger as-child>
                        <Button
                            size="sm"
                            class="rounded-l-none border-l border-primary-foreground/20 px-2"
                            :disabled="disabled || busy"
                            aria-label="More resolve options"
                        >
                            <ChevronDown />
                        </Button>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="start" class="w-64">
                        <DropdownMenuItem
                            @select="setStatus({ status: 'resolved' })"
                            >Resolve now</DropdownMenuItem
                        >
                        <DropdownMenuItem
                            :disabled="!issue.last_release"
                            @select="
                                setStatus({
                                    status: 'resolved',
                                    in_next_release: true,
                                })
                            "
                        >
                            <div class="grid">
                                <span>Resolve in the next release</span>
                                <span class="text-xs text-muted-foreground">
                                    {{
                                        issue.last_release
                                            ? `Events of ${issue.last_release} do not reopen it.`
                                            : 'The issue has no release.'
                                    }}
                                </span>
                            </div>
                        </DropdownMenuItem>
                    </DropdownMenuContent>
                </DropdownMenu>
            </div>

            <DropdownMenu>
                <DropdownMenuTrigger as-child>
                    <Button
                        size="sm"
                        variant="outline"
                        :disabled="disabled || busy"
                        ><BellOff /> Mute <ChevronDown
                    /></Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="start">
                    <DropdownMenuLabel
                        class="text-xs font-normal text-muted-foreground"
                        >A muted issue sends no alert.</DropdownMenuLabel
                    >
                    <DropdownMenuItem @select="muteFor(1)"
                        >For 1 hour</DropdownMenuItem
                    >
                    <DropdownMenuItem @select="muteFor(24)"
                        >For 24 hours</DropdownMenuItem
                    >
                    <DropdownMenuItem @select="muteFor(24 * 7)"
                        >For 7 days</DropdownMenuItem
                    >
                    <DropdownMenuItem @select="customMute = true"
                        >Until a date…</DropdownMenuItem
                    >
                    <DropdownMenuSeparator />
                    <DropdownMenuItem @select="muteFor(null)"
                        >Until I unmute it</DropdownMenuItem
                    >
                </DropdownMenuContent>
            </DropdownMenu>
        </template>

        <Button
            v-else
            size="sm"
            variant="outline"
            :disabled="disabled || busy"
            @click="setStatus({ status: 'unresolved' })"
        >
            <RotateCcw />
            {{ issue.status === 'muted' ? 'Unmute' : 'Unresolve' }}
        </Button>

        <DropdownMenu>
            <DropdownMenuTrigger as-child>
                <Button
                    size="sm"
                    variant="outline"
                    :disabled="disabled"
                    data-test="assign-button"
                >
                    <UserRound />
                    {{ issue.assignee ? issue.assignee.name : 'Assign' }}
                    <ChevronDown />
                </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent
                align="start"
                class="max-h-72 w-56 overflow-y-auto"
            >
                <DropdownMenuItem
                    v-for="member in members"
                    :key="member.id"
                    @select="assign(member.id)"
                >
                    <span class="flex-1">{{ member.name }}</span>
                    <Check
                        v-if="issue.assignee?.id === member.id"
                        class="size-4"
                    />
                </DropdownMenuItem>
                <template v-if="issue.assignee">
                    <DropdownMenuSeparator />
                    <DropdownMenuItem @select="assign(null)"
                        >Remove the assignee</DropdownMenuItem
                    >
                </template>
            </DropdownMenuContent>
        </DropdownMenu>

        <Dialog v-model:open="customMute">
            <DialogContent class="sm:max-w-sm">
                <DialogHeader>
                    <DialogTitle>Mute until a date</DialogTitle>
                    <DialogDescription
                        >The issue opens again at this time. The time is in your
                        time zone.</DialogDescription
                    >
                </DialogHeader>
                <form class="grid gap-2" @submit.prevent="muteUntilDate">
                    <Label for="mute-until">End of the mute</Label>
                    <Input
                        id="mute-until"
                        v-model="muteUntil"
                        type="datetime-local"
                        required
                    />
                    <DialogFooter class="mt-2">
                        <Button
                            type="button"
                            variant="outline"
                            @click="customMute = false"
                            >Cancel</Button
                        >
                        <Button type="submit" :disabled="!muteUntil"
                            >Mute</Button
                        >
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    </div>
</template>
