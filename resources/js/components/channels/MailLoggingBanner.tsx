import { usePage } from '@inertiajs/react';

import { Banner } from '@/components/common/Banner';

const SET_UP_EMAIL = 'https://github.com/amedina068/mothtrap#run-in-production';

/**
 * Says why the server sends no email. The text comes from the shared
 * `mail_health` prop. With a mailer that sends email, the banner shows
 * nothing.
 */
export function MailLoggingBanner() {
    const { mail_health: mailHealth } = usePage().props;

    if (!mailHealth) {
        return null;
    }

    return (
        <Banner variant="warning" role="status" title={mailHealth}>
            <a
                href={SET_UP_EMAIL}
                target="_blank"
                rel="noopener noreferrer"
                className="rounded-sm font-medium underline underline-offset-4 focus-ring"
            >
                Set up email
            </a>
        </Banner>
    );
}
