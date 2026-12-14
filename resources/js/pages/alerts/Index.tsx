import { Head, Link } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import { useRef, useState } from 'react';

import { DeleteRuleDialog } from '@/components/alerts/DeleteRuleDialog';
import { RuleForm } from '@/components/alerts/RuleForm';
import { RuleList } from '@/components/alerts/RuleList';
import { MailLoggingBanner } from '@/components/channels/MailLoggingBanner';
import { Banner } from '@/components/common/Banner';
import { EmptyState } from '@/components/common/EmptyState';
import { Button } from '@/components/ui/button';
import { useMutation } from '@/hooks/use-mutation';
import AppLayout from '@/layouts/AppLayout';
import { index as channelsIndex } from '@/routes/channels';
import { show as projectShow } from '@/routes/projects';
import {
    index as alertsIndex,
    destroy as destroyRule,
    update as updateRule,
} from '@/routes/projects/alerts';
import type { AlertChannel, AlertRule, AlertTrigger } from '@/types/alerts';
import type { ProjectRef } from '@/types/projects';

type IndexProps = {
    project: ProjectRef;
    rules: AlertRule[];
    channels: AlertChannel[];
    /** The environments that are not hidden. The rule editor uses them. */
    environments: string[];
    levels: string[];
    triggers: AlertTrigger[];
    can: { manage: boolean };
};

/**
 * The mutations keep the page state. Without it, Inertia mounts the page
 * again after each visit, and the delete dialog cannot give the focus to
 * the h1 of the page.
 */
export default function Index({
    project,
    rules,
    channels,
    environments,
    levels,
    triggers,
    can,
}: IndexProps) {
    const { run, processing } = useMutation();
    // A new key for each open gives the form fresh values.
    const [form, setForm] = useState({
        open: false,
        key: 0,
        rule: null as AlertRule | null,
    });
    const [deleting, setDeleting] = useState<AlertRule | null>(null);
    const [confirmOpen, setConfirmOpen] = useState(false);
    const heading = useRef<HTMLHeadingElement>(null);

    const openForm = (rule: AlertRule | null) =>
        setForm((current) => ({ open: true, key: current.key + 1, rule }));

    const newRuleButton = (
        <Button onClick={() => openForm(null)}>
            <Plus aria-hidden />
            New rule
        </Button>
    );

    function toggleActive(rule: AlertRule): void {
        run(
            `active-${rule.id}`,
            updateRule({ project: project.id, alertRule: rule.id }),
            { data: { is_active: !rule.is_active }, preserveState: true },
        );
    }

    function askDelete(rule: AlertRule): void {
        setDeleting(rule);
        setConfirmOpen(true);
    }

    function remove(): void {
        const rule = deleting;

        if (rule === null) {
            return;
        }

        run(
            'delete',
            destroyRule({ project: project.id, alertRule: rule.id }),
            { preserveState: true, onSuccess: () => setConfirmOpen(false) },
        );
    }

    return (
        <AppLayout
            breadcrumbs={[
                { title: project.name, href: projectShow(project.id) },
                { title: 'Alerts', href: alertsIndex(project.id) },
            ]}
        >
            <Head title={`Alert rules - ${project.name}`} />

            <div className="flex flex-col gap-8">
                <header className="flex flex-wrap items-start justify-between gap-4">
                    <div className="flex min-w-0 flex-col gap-1">
                        <h1
                            ref={heading}
                            tabIndex={-1}
                            className="text-xl font-semibold text-foreground"
                        >
                            Alert rules
                        </h1>
                        <p className="text-muted-foreground sm:text-sm">
                            A rule sends a message to its channels when an issue
                            of {project.name} matches it. A muted issue sends no
                            alert.
                        </p>
                        {!can.manage && (
                            <p className="text-muted-foreground sm:text-sm">
                                Only an owner or an admin can change the rules.
                            </p>
                        )}
                    </div>
                    {/* With no rule, the empty state has the one primary action. */}
                    {can.manage && rules.length > 0 && newRuleButton}
                </header>

                {channels.length === 0 && (
                    <Banner
                        variant="warning"
                        title="The organization has no notification channel."
                        action={
                            can.manage && (
                                <Link
                                    href={channelsIndex()}
                                    className="rounded-sm font-medium text-foreground underline underline-offset-2 focus-ring sm:text-sm"
                                >
                                    Add a channel
                                </Link>
                            )
                        }
                    >
                        A rule sends nothing until it has a channel.
                    </Banner>
                )}

                <MailLoggingBanner />

                {rules.length > 0 ? (
                    <RuleList
                        rules={rules}
                        channels={channels}
                        canManage={can.manage}
                        onEdit={openForm}
                        onToggleActive={toggleActive}
                        onDelete={askDelete}
                        toggling={(rule) => processing(`active-${rule.id}`)}
                    />
                ) : (
                    <EmptyState
                        title="No alert rules."
                        description="A rule sends an email, a Slack or Discord message, or a webhook when a new issue starts or a resolved issue comes back."
                        action={can.manage && newRuleButton}
                    />
                )}
            </div>

            {can.manage && (
                <RuleForm
                    key={form.key}
                    open={form.open}
                    onOpenChange={(open) =>
                        setForm((current) => ({ ...current, open }))
                    }
                    project={project}
                    rule={form.rule}
                    channels={channels}
                    environments={environments}
                    levels={levels}
                    triggers={triggers}
                    fallbackFocus={heading}
                />
            )}

            <DeleteRuleDialog
                ruleName={deleting?.name ?? ''}
                open={confirmOpen}
                onOpenChange={setConfirmOpen}
                onConfirm={remove}
                processing={processing('delete')}
                fallbackFocus={heading}
            />
        </AppLayout>
    );
}
