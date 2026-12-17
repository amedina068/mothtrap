import { usePage } from '@inertiajs/react';

import { Banner } from '@/components/common/Banner';
import { Time } from '@/components/common/Time';
import { Button } from '@/components/ui/button';
import { useMutation } from '@/hooks/use-mutation';
import { destroy as hideNotice } from '@/routes/projects/legacy-notice';

/**
 * The notice of a project page when the project sent Sentry or Rollbar
 * payloads in the last 7 days. The shared prop `legacy_notice` holds it. A
 * member can hide it for 7 days.
 */
export function LegacySdkNotice() {
    const { legacy_notice: notice } = usePage().props;
    const { run, processing } = useMutation();

    if (!notice || notice.protocols.length === 0) {
        return null;
    }

    const names = notice.protocols.map((use) => use.label).join(' and ');

    return (
        <div className="mb-6">
            <Banner
                variant="warning"
                role="status"
                title={`This project still sends ${names} payloads.`}
                action={
                    <Button
                        size="sm"
                        variant="outline"
                        loading={processing('hide')}
                        onClick={() =>
                            run('hide', hideNotice(notice.project_id), {
                                preserveState: true,
                            })
                        }
                    >
                        Hide notice for 7 days
                    </Button>
                }
            >
                <div className="flex flex-col gap-1">
                    <p>
                        The Sentry and Rollbar SDKs are deprecated. v1.0.0
                        removes them. Move each app to a rustybar SDK.
                    </p>
                    <ul className="flex flex-col gap-0.5">
                        {notice.protocols.map((use) => (
                            <li key={use.protocol}>
                                Last {use.label} payload:{' '}
                                <Time value={use.last_used_at} />
                            </li>
                        ))}
                    </ul>
                    <p>
                        <a
                            href={notice.migrate_url}
                            className="font-medium underline underline-offset-4"
                        >
                            Read the migration guide
                        </a>
                    </p>
                </div>
            </Banner>
        </div>
    );
}
