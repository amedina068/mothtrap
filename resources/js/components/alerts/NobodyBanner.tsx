import { Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Banner } from '@/components/common/Banner';
import { index as channelsIndex } from '@/routes/channels';
import type { SilentAlerts } from '@/types/channels';

/** The most rules or channels that a sentence names. */
const NAMED = 3;

const LINK_CLASS =
    'rounded-sm font-medium text-foreground underline underline-offset-2 focus-ring';

const list = new Intl.ListFormat('en', { style: 'long', type: 'conjunction' });

function names(all: string[]): string {
    const named = all.slice(0, NAMED);
    const more = all.length - named.length;

    return list.format(more > 0 ? [...named, `${more} more`] : named);
}

function title(projectName: string, { rules, every }: SilentAlerts): string {
    if (every) {
        return `No one gets the alerts of ${projectName}.`;
    }

    return `No one gets the alerts of the ${rules.length === 1 ? 'rule' : 'rules'} ${names(rules)} in ${projectName}.`;
}

/** The channels of the rules that do not work, and what to do. */
function causes(
    { paused, no_email, has_channel }: SilentAlerts,
    canManage: boolean,
    ownChannels: boolean,
): ReactNode {
    const another = has_channel ? 'choose another' : 'add another';
    const them = paused.length === 1 ? 'it' : 'them';

    return (
        <>
            {paused.length > 0 && (
                <>
                    {names(paused)} {paused.length === 1 ? 'is' : 'are'} paused.{' '}
                    {!canManage && `Ask an admin to turn ${them} on.`}
                    {canManage && ownChannels && (
                        <>
                            Turn {them} on in{' '}
                            <Link
                                href={channelsIndex().url}
                                className={LINK_CLASS}
                            >
                                Channels
                            </Link>
                            , or {another} channel.
                        </>
                    )}
                    {canManage &&
                        !ownChannels &&
                        `${has_channel ? 'Choose' : 'Add'} another channel.`}
                </>
            )}
            {paused.length > 0 && no_email.length > 0 && ' '}
            {no_email.length > 0 &&
                `${names(no_email)} ${no_email.length === 1 ? 'gets' : 'get'} no alerts, because this server does not send email.`}
            {!canManage && paused.length === 0 && (
                <>
                    {no_email.length > 0 && ' '}
                    {has_channel
                        ? 'Ask an admin to choose a channel in the alert rules of this project.'
                        : 'Ask an admin to add a channel.'}
                </>
            )}
        </>
    );
}

type NobodyBannerProps = {
    project: { id: number; name: string };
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
    project,
    silent,
    canManage,
    href,
}: NobodyBannerProps) {
    // The page of the channels shows one organization. The project of a user
    // with two organizations can be in the other one.
    const ownChannels = usePage().props.workspace?.projects.some(
        ({ id }) => id === project.id,
    );
    const explains =
        !canManage || silent.paused.length > 0 || silent.no_email.length > 0;

    return (
        <Banner
            variant="warning"
            role="status"
            title={title(project.name, silent)}
            action={
                canManage &&
                href && (
                    <Link
                        href={href.url}
                        className={`${LINK_CLASS} sm:text-sm`}
                    >
                        {silent.has_channel
                            ? 'Choose a channel'
                            : 'Add a channel'}
                    </Link>
                )
            }
        >
            {explains && causes(silent, canManage, ownChannels ?? false)}
        </Banner>
    );
}
