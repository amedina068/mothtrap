import { usePage } from '@inertiajs/react';

import { Banner } from '@/components/common/Banner';

/**
 * Says that email alerts stay on this server (MAIL_MAILER is log or
 * array). The text comes from the shared `mail_health` prop. With a mailer
 * that sends email, the banner shows nothing.
 */
export function MailLoggingBanner() {
    const { mail_health: mailHealth } = usePage().props;

    if (!mailHealth) {
        return null;
    }

    return (
        <Banner
            variant="warning"
            role="status"
            title="Email alerts stay on this server."
        >
            {mailHealth}
        </Banner>
    );
}
