import { Head } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import { useRef, useState } from 'react';

import { ChooseChannel } from '@/components/alerts/ChooseChannel';
import { DeleteRuleDialog } from '@/components/alerts/DeleteRuleDialog';
import { FailedSends } from '@/components/alerts/FailedSends';
import { NobodyBanner } from '@/components/alerts/NobodyBanner';
import { RuleForm } from '@/components/alerts/RuleForm';
import { RuleList } from '@/components/alerts/RuleList';
import { MailLoggingBanner } from '@/components/channels/MailLoggingBanner';
import { EmptyState } from '@/components/common/EmptyState';
import { Button } from '@/components/ui/button';
import { useConfirmRemoval } from '@/hooks/use-confirm-removal';
import { useMutation } from '@/hooks/use-mutation';
import AppLayout from '@/layouts/AppLayout';
import { show as projectShow } from '@/routes/projects';
import {
    index as alertsIndex,
    destroy as destroyRule,
    update as updateRule,
} from '@/routes/projects/alerts';
import type { AlertChannel, AlertRule, AlertTrigger } from '@/types/alerts';
import type { ProjectAlerts } from '@/types/channels';
import type { ProjectRef } from '@/types/projects';

type IndexProps = {
    project: ProjectRef;
    rules: AlertRule[];
    channels: AlertChannel[];
    /** The environments that are not hidden. The rule editor uses them. */
    environments: string[];
    /** The number of environments that `environments` does not have. */
    omitted_environments: number;
    levels: string[];
    triggers: AlertTrigger[];
    alerts: ProjectAlerts;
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
    omitted_environments,
    levels,
    triggers,
    alerts,
    can,
}: IndexProps) {
    const { run, processing } = useMutation();
    // A new key for each open gives the form fresh values.
    const [form, setForm] = useState({
        open: false,
        key: 0,
        rule: null as AlertRule | null,
    });
    const removal = useConfirmRemoval((rule: AlertRule) =>
        destroyRule({ project: project.id, alertRule: rule.id }),
    );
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

    return (
        <AppLayout
            breadcrumbs={[
                { title: project.name, href: projectShow(project.id) },
                { title: 'Alerts', href: alertsIndex(project.id) },
            ]}
        >
            <Head title={`Alerts - ${project.name}`} />

            <div className="flex flex-col gap-8">
                <header className="flex flex-wrap items-start justify-between gap-4">
                    <div className="flex min-w-0 flex-col gap-1">
                        <h1
                            ref={heading}
                            tabIndex={-1}
                            className="text-xl font-semibold text-foreground"
                        >
                            Alerts
                        </h1>
                        <p className="wrap-anywhere text-muted-foreground sm:text-sm">
                            Get a message when an error matches a rule.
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

                {alerts.silent && (
                    <NobodyBanner
                        project={project}
                        silent={alerts.silent}
                        canManage={can.manage}
                    />
                )}

                {can.manage && (
                    <ChooseChannel
                        project={project}
                        alerts={alerts}
                        className="rounded-xl bg-card p-5 text-card-foreground shadow-sm ring-1 ring-edge"
                        onSaved={() => heading.current?.focus()}
                    />
                )}

                {channels.some((channel) => channel.type === 'email') && (
                    <MailLoggingBanner />
                )}

                <FailedSends
                    projectId={project.id}
                    rules={rules}
                    channels={channels}
                />

                {rules.length > 0 ? (
                    <div className="flex flex-col gap-4">
                        <RuleList
                            rules={rules}
                            channels={channels}
                            canManage={can.manage}
                            onEdit={openForm}
                            onToggleActive={toggleActive}
                            onDelete={removal.ask}
                            toggling={(rule) => processing(`active-${rule.id}`)}
                        />
                        <p className="text-sm text-muted-foreground">
                            Each rule sends at most 10 alerts in 5 minutes. Then
                            one message has the count of the others. A muted
                            issue sends no alert.
                        </p>
                    </div>
                ) : (
                    <EmptyState
                        title="No alert rules."
                        description="A rule sends an email, a chat message, a PagerDuty incident or a webhook when a new issue starts or a resolved issue comes back."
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
                    omittedEnvironments={omitted_environments}
                    levels={levels}
                    triggers={triggers}
                    fallbackFocus={heading}
                />
            )}

            <DeleteRuleDialog
                ruleName={removal.target?.name ?? ''}
                {...removal.dialog}
                fallbackFocus={heading}
            />
        </AppLayout>
    );
}
