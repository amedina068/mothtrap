<script setup lang="ts">
import { Head, router, useForm, usePage } from '@inertiajs/vue3';
import { UserPlus } from '@lucide/vue';
import { computed, ref } from 'vue';

import CopyField from '@/components/common/CopyField.vue';
import NativeSelect from '@/components/common/NativeSelect.vue';
import PageHeader from '@/components/common/PageHeader.vue';
import Panel from '@/components/common/Panel.vue';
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
    destroy as removeMember,
    invite,
    update as updateMember,
} from '@/routes/members';
import { destroy as revokeInvitation } from '@/routes/members/invitations';

type MemberRow = {
    id: number;
    name: string;
    // Only an owner or an admin gets the email.
    email?: string;
    role: string;
    joined_at: string | null;
};
type InvitationRow = {
    id: number;
    email: string;
    role: string;
    expires_at: string;
    expired: boolean;
    invited_by: string | null;
};

const props = defineProps<{
    members: MemberRow[];
    invitations: InvitationRow[];
    roles: string[];
    can: { manage: boolean; manageOwners: boolean };
}>();

const page = usePage();
const currentUserId = computed(() => page.props.auth.user.id);

const form = useForm({ email: '', role: 'member' });
const link = ref<{ email: string; url: string } | null>(null);
const removing = ref<MemberRow | null>(null);

const roleDescriptions: Record<string, string> = {
    owner: 'Everything, also the owner role.',
    admin: 'Projects, keys, alerts, channels and members.',
    member: 'Reads all projects and works on the issues.',
};

const roleOptions = computed(() =>
    props.roles
        .filter((role) => role !== 'owner' || props.can.manageOwners)
        .map((role) => ({ value: role, label: role })),
);

function sendInvite(): void {
    form.submit(invite(), {
        preserveScroll: true,
        onFlash: (flash) => {
            const invitation = (flash as Record<string, unknown>).invitation as
                { email: string; url: string } | undefined;

            if (invitation) {
                link.value = invitation;
            }
        },
        onSuccess: () => form.reset('email'),
    });
}

function changeRole(member: MemberRow, role: string | number | null): void {
    router.patch(
        updateMember(member.id).url,
        { role },
        { preserveScroll: true },
    );
}

function canEdit(member: MemberRow): boolean {
    return (
        props.can.manage && (member.role !== 'owner' || props.can.manageOwners)
    );
}

function remove(): void {
    if (removing.value) {
        router.delete(removeMember(removing.value.id).url, {
            preserveScroll: true,
            onFinish: () => (removing.value = null),
        });
    }
}
</script>

<template>
    <Head title="Members" />

    <div class="mx-auto flex w-full max-w-4xl flex-col gap-6 px-4 py-6 sm:px-6">
        <PageHeader
            title="Members"
            description="Public sign-up is off. A person joins with an invitation link from an admin."
        />

        <Panel v-if="can.manage" title="Invite a person">
            <form
                class="grid gap-3 sm:grid-cols-[1fr_10rem_auto] sm:items-end"
                @submit.prevent="sendInvite"
            >
                <div class="grid gap-2">
                    <Label for="invite-email">Email address</Label>
                    <Input
                        id="invite-email"
                        v-model="form.email"
                        type="email"
                        required
                        placeholder="dev@example.com"
                    />
                </div>
                <div class="grid gap-2">
                    <Label for="invite-role">Role</Label>
                    <NativeSelect
                        id="invite-role"
                        v-model="form.role"
                        :options="roleOptions"
                    />
                </div>
                <Button type="submit" :disabled="form.processing"
                    ><UserPlus /> Make a link</Button
                >
            </form>
            <InputError
                class="mt-2"
                :message="form.errors.email ?? form.errors.role"
            />
            <p class="mt-2 text-xs text-muted-foreground">
                {{ roleDescriptions[form.role] }}
            </p>
            <div
                v-if="link"
                class="mt-4 rounded-lg border border-emerald-600/30 bg-emerald-500/5 p-3"
                role="status"
            >
                <p class="mb-2 text-sm">
                    Send this link to
                    <span class="font-medium">{{ link.email }}</span>. It works
                    one time, for 7 days. rustybar shows it only now.
                </p>
                <CopyField :value="link.url" label="the invitation link" />
            </div>
        </Panel>

        <Panel
            title="Members"
            :description="`${members.length} ${members.length === 1 ? 'person' : 'people'}`"
            flush
        >
            <ul class="divide-y">
                <li
                    v-for="member in members"
                    :key="member.id"
                    class="flex flex-col gap-2 px-4 py-3 sm:flex-row sm:items-center sm:justify-between"
                >
                    <div class="min-w-0">
                        <p class="text-sm font-medium break-words">
                            {{ member.name }}
                            <span
                                v-if="member.id === currentUserId"
                                class="text-xs font-normal text-muted-foreground"
                                >(you)</span
                            >
                        </p>
                        <p
                            v-if="member.email"
                            class="text-xs break-all text-muted-foreground"
                        >
                            {{ member.email }}
                        </p>
                    </div>
                    <div class="flex items-center gap-2">
                        <NativeSelect
                            v-if="canEdit(member)"
                            :model-value="member.role"
                            :options="
                                roles
                                    .filter(
                                        (role) =>
                                            role !== 'owner' ||
                                            can.manageOwners,
                                    )
                                    .map((role) => ({
                                        value: role,
                                        label: role,
                                    }))
                            "
                            :label="`Role of ${member.name}`"
                            class="w-32"
                            @update:model-value="
                                (role) => changeRole(member, role ?? null)
                            "
                        />
                        <span
                            v-else
                            class="rounded-sm border px-1.5 py-px font-mono text-xs"
                            >{{ member.role }}</span
                        >
                        <Button
                            v-if="canEdit(member)"
                            size="sm"
                            variant="ghost"
                            class="text-red-600 dark:text-red-400"
                            @click="removing = member"
                        >
                            Remove
                        </Button>
                    </div>
                </li>
            </ul>
        </Panel>

        <Panel v-if="invitations.length" title="Open invitations" flush>
            <ul class="divide-y">
                <li
                    v-for="invitation in invitations"
                    :key="invitation.id"
                    class="flex flex-col gap-2 px-4 py-3 sm:flex-row sm:items-center sm:justify-between"
                >
                    <div class="min-w-0">
                        <p class="text-sm break-all">
                            {{ invitation.email }}
                            <span
                                class="font-mono text-xs text-muted-foreground"
                                >{{ invitation.role }}</span
                            >
                        </p>
                        <p class="text-xs text-muted-foreground">
                            <template v-if="invitation.expired"
                                >Expired</template
                            >
                            <template v-else
                                >Expires
                                <span
                                    :title="
                                        formatDateTime(invitation.expires_at)
                                    "
                                    >{{ timeAgo(invitation.expires_at) }}</span
                                ></template
                            >
                            <template v-if="invitation.invited_by">
                                / from {{ invitation.invited_by }}</template
                            >
                        </p>
                    </div>
                    <Button
                        v-if="can.manage"
                        size="sm"
                        variant="ghost"
                        @click="
                            router.delete(revokeInvitation(invitation.id).url, {
                                preserveScroll: true,
                            })
                        "
                    >
                        Remove
                    </Button>
                </li>
            </ul>
        </Panel>

        <Dialog
            :open="removing !== null"
            @update:open="(value) => !value && (removing = null)"
        >
            <DialogContent class="sm:max-w-md">
                <DialogHeader>
                    <DialogTitle>Remove {{ removing?.name }}?</DialogTitle>
                    <DialogDescription
                        >The person loses access to the projects of the
                        organization. Their assigned issues get no
                        assignee.</DialogDescription
                    >
                </DialogHeader>
                <DialogFooter>
                    <Button variant="outline" @click="removing = null"
                        >Cancel</Button
                    >
                    <Button variant="destructive" @click="remove"
                        >Remove</Button
                    >
                </DialogFooter>
            </DialogContent>
        </Dialog>
    </div>
</template>
