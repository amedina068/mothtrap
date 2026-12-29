import { usePage } from '@inertiajs/react';
import { TriangleAlert } from 'lucide-react';
import type { ReactNode } from 'react';

import { Time } from '@/components/common/Time';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
    CHANNEL_PROBLEMS,
    channelProblem,
    type ChannelProblem,
} from '@/lib/channels';
import { eventCount, formatNumber } from '@/lib/format';
import { cn } from '@/lib/utils';
import type { AlertChannel, AlertRule, AlertTrigger } from '@/types/alerts';

export const TRIGGER_LABELS: Record<AlertTrigger, string> = {
    new_issue: 'A new issue',
    regression: 'A resolved issue comes back',
    threshold: 'An issue gets many events',
};

/** `1 minute`, `1,440 minutes`. */
function minuteCount(minutes: number): string {
    return `${formatNumber(minutes)} ${minutes === 1 ? 'minute' : 'minutes'}`;
}

/** The "Send when" text of a rule. A threshold rule names its numbers. */
export function triggerText(rule: AlertRule): string {
    if (rule.trigger === 'threshold') {
        return `${eventCount(rule.threshold_count ?? 0)} in ${minuteCount(rule.threshold_window_minutes ?? 0)}`;
    }

    return TRIGGER_LABELS[rule.trigger] ?? rule.trigger;
}

function Detail({
    label,
    className,
    children,
}: {
    label: string;
    className?: string;
    children: ReactNode;
}) {
    return (
        <div className={cn('flex min-w-0 flex-col gap-0.5', className)}>
            <dt className="text-muted-foreground sm:text-sm">{label}</dt>
            <dd className="break-words text-foreground sm:text-sm">
                {children}
            </dd>
        </div>
    );
}

const PROBLEM_VARIANTS = {
    paused: 'secondary',
    'no-email': 'warning',
    failed: 'destructive',
} as const satisfies Record<ChannelProblem, string>;

function RuleChannels({
    ids,
    channels,
}: {
    ids: number[];
    channels: Map<number, AlertChannel>;
}) {
    const { mail_health: mailHealth } = usePage().props;
    const named = ids.flatMap((id) => channels.get(id) ?? []);

    if (named.length === 0) {
        return (
            <span className="inline-flex items-start gap-1.5 text-warning">
                <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
                No channel. This rule sends nothing.
            </span>
        );
    }

    return (
        <ul className="flex flex-wrap gap-1.5">
            {named.map((channel) => {
                const problem = channelProblem(channel, mailHealth);
                const broken = problem !== null && problem !== 'paused';

                return (
                    <li key={channel.id} className="flex max-w-full">
                        <Badge
                            variant={
                                problem
                                    ? PROBLEM_VARIANTS[problem]
                                    : 'secondary'
                            }
                            className={cn(
                                'max-w-full break-all whitespace-normal inset-ring-0',
                                !broken && 'text-foreground',
                            )}
                        >
                            {broken && <TriangleAlert aria-hidden />}
                            {channel.name}
                            {problem && (
                                <span
                                    className={cn(
                                        'break-normal',
                                        !broken && 'text-muted-foreground',
                                    )}
                                >
                                    ({CHANNEL_PROBLEMS[problem]})
                                </span>
                            )}
                        </Badge>
                    </li>
                );
            })}
        </ul>
    );
}

type RuleListProps = {
    rules: AlertRule[];
    channels: AlertChannel[];
    canManage: boolean;
    onEdit: (rule: AlertRule) => void;
    onToggleActive: (rule: AlertRule) => void;
    onDelete: (rule: AlertRule) => void;
    /** True while the pause or resume request of the rule runs. */
    toggling: (rule: AlertRule) => boolean;
};

/** The limits of a threshold rule. With a cooldown of 0, it has none. */
function cooldownText(minutes: number): string {
    return minutes > 0
        ? `at most one for each issue in ${minuteCount(minutes)}`
        : 'no cooldown';
}

/** The alert rules of a project, one card for each rule. */
export function RuleList({
    rules,
    channels,
    canManage,
    onEdit,
    onToggleActive,
    onDelete,
    toggling,
}: RuleListProps) {
    const channelsById = new Map(
        channels.map((channel) => [channel.id, channel]),
    );

    return (
        <ul className="flex flex-col gap-4">
            {rules.map((rule) => (
                <li
                    key={rule.id}
                    className="flex flex-col gap-4 rounded-xl bg-card p-5 text-card-foreground shadow-sm ring-1 ring-edge"
                >
                    <div className="flex flex-wrap items-start justify-between gap-3">
                        <div className="flex min-w-0 flex-wrap items-center gap-2">
                            <h2 className="min-w-0 text-base font-semibold break-words">
                                {rule.name}
                            </h2>
                            <Badge
                                variant={
                                    rule.is_active ? 'success' : 'secondary'
                                }
                                className="inset-ring-0"
                            >
                                {rule.is_active ? 'Active' : 'Paused'}
                            </Badge>
                        </div>
                        {canManage && (
                            <div className="flex shrink-0 gap-2">
                                <Button
                                    size="sm"
                                    variant="ghost"
                                    aria-label={`Edit the rule ${rule.name}`}
                                    onClick={() => onEdit(rule)}
                                >
                                    Edit
                                </Button>
                                <Button
                                    size="sm"
                                    variant="ghost"
                                    loading={toggling(rule)}
                                    aria-label={`${rule.is_active ? 'Pause' : 'Resume'} the rule ${rule.name}`}
                                    onClick={() => onToggleActive(rule)}
                                >
                                    {rule.is_active ? 'Pause' : 'Resume'}
                                </Button>
                                <Button
                                    size="sm"
                                    variant="ghost"
                                    className="text-destructive hover:text-destructive"
                                    aria-label={`Delete the rule ${rule.name}`}
                                    onClick={() => onDelete(rule)}
                                >
                                    Delete
                                </Button>
                            </div>
                        )}
                    </div>

                    <dl className="grid grid-cols-2 gap-x-6 gap-y-3 lg:grid-cols-4">
                        <Detail label="Send when">{triggerText(rule)}</Detail>
                        <Detail label="Environment">
                            {rule.environment ? (
                                <span className="font-mono text-[0.8125rem]">
                                    {rule.environment}
                                </span>
                            ) : (
                                'All environments'
                            )}
                        </Detail>
                        <Detail label="Level">
                            {rule.min_level
                                ? `${rule.min_level} or more severe`
                                : 'All levels'}
                        </Detail>
                        {/* The time of the match, not of a delivery: the send
                            comes later and can fail. */}
                        <Detail label="Last triggered">
                            <Time value={rule.last_fired_at} />
                            {rule.trigger === 'threshold' && (
                                <span className="text-muted-foreground">
                                    {' '}
                                    ({cooldownText(rule.cooldown_minutes)})
                                </span>
                            )}
                        </Detail>
                        <Detail
                            label="Channels"
                            className="col-span-2 lg:col-span-4"
                        >
                            <RuleChannels
                                ids={rule.channel_ids}
                                channels={channelsById}
                            />
                        </Detail>
                    </dl>
                </li>
            ))}
        </ul>
    );
}
