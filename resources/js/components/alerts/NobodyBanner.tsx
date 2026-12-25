import { Link } from '@inertiajs/react';

import { Banner } from '@/components/common/Banner';
import { index as channelsIndex } from '@/routes/channels';

type NobodyBannerProps = {
    projectName: string;
    /** Only an admin or an owner can add a channel. */
    canManage: boolean;
};

/**
 * Says that the alerts of the project go to no one. The server decides it in
 * the `alerts_reach_nobody` prop. A lasting condition is a polite status.
 */
export function NobodyBanner({ projectName, canManage }: NobodyBannerProps) {
    return (
        <Banner
            variant="warning"
            role="status"
            title={`No one gets the alerts of ${projectName}.`}
            action={
                canManage && (
                    <Link
                        href={channelsIndex()}
                        className="rounded-sm font-medium text-foreground underline underline-offset-2 focus-ring sm:text-sm"
                    >
                        Add a channel
                    </Link>
                )
            }
        >
            {!canManage && 'Ask an admin to add a channel.'}
        </Banner>
    );
}
