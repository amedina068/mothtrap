import { Link } from '@inertiajs/react';

import { Banner } from '@/components/common/Banner';
import type { SilentAlerts } from '@/types/channels';

/** The most rules that the title names. */
const NAMED_RULES = 3;

const list = new Intl.ListFormat('en', { style: 'long', type: 'conjunction' });

function title(projectName: string, { rules, every }: SilentAlerts): string {
    if (every) {
        return `No one gets the alerts of ${projectName}.`;
    }

    const names = rules.slice(0, NAMED_RULES);
    const more = rules.length - names.length;
    const text = list.format(more > 0 ? [...names, `${more} more`] : names);

    return `No one gets the alerts of the ${rules.length === 1 ? 'rule' : 'rules'} ${text} in ${projectName}.`;
}

type NobodyBannerProps = {
    projectName: string;
    silent: SilentAlerts;
    /** Only an admin or an owner can choose or add a channel. */
    canManage: boolean;
    /** The page of the alert rules, where an admin chooses the channel. */
    href?: { url: string };
};

/**
 * Says that the alerts of some rules reach no one. The server decides it:
 * see `queries::channels`. A lasting condition is a polite status.
 */
export function NobodyBanner({
    projectName,
    silent,
    canManage,
    href,
}: NobodyBannerProps) {
    return (
        <Banner
            variant="warning"
            role="status"
            title={title(projectName, silent)}
            action={
                canManage &&
                href && (
                    <Link
                        href={href.url}
                        className="rounded-sm font-medium text-foreground underline underline-offset-2 focus-ring sm:text-sm"
                    >
                        {silent.has_channel
                            ? 'Choose a channel'
                            : 'Add a channel'}
                    </Link>
                )
            }
        >
            {!canManage &&
                (silent.has_channel
                    ? 'Ask an admin to choose a channel in the alert rules of this project.'
                    : 'Ask an admin to add a channel.')}
        </Banner>
    );
}
