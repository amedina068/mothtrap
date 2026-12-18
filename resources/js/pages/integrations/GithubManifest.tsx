import { Head, Link } from '@inertiajs/react';

import { Banner } from '@/components/common/Banner';
import { Button } from '@/components/ui/button';
import AppLayout from '@/layouts/AppLayout';
import { index } from '@/routes/integrations';

type GithubManifestProps = {
    /** The GitHub form URL, with the single-use state. */
    action: string;
    /** The JSON text of the manifest. */
    manifest: string;
    details: {
        host: string;
        organization: string | null;
        name: string;
        reachable: boolean;
    };
};

/**
 * The last step before GitHub. The form posts the manifest to GitHub, which
 * shows the app and creates it. The post leaves Mothtrap, so it is a plain
 * HTML form, not an Inertia visit.
 */
export default function GithubManifest({
    action,
    manifest,
    details,
}: GithubManifestProps) {
    return (
        <AppLayout>
            <Head title="Create the GitHub App" />

            <div className="flex max-w-2xl flex-col gap-8">
                <div className="flex flex-col gap-1">
                    <h1 className="text-xl font-semibold">
                        Create the GitHub App
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        GitHub shows the app {details.name} on {details.host}
                        {details.organization
                            ? ` for the organization ${details.organization}`
                            : ' for your personal account'}
                        . Select Create GitHub App on GitHub. GitHub then sends
                        you back to Mothtrap.
                    </p>
                </div>

                {!details.reachable && (
                    <Banner
                        variant="warning"
                        title="GitHub cannot reach this instance."
                    >
                        The app gets no webhook. Resolve by commit uses deploys
                        only.
                    </Banner>
                )}

                <form
                    method="post"
                    action={action}
                    className="flex flex-wrap gap-3"
                >
                    <input type="hidden" name="manifest" value={manifest} />
                    <Button type="submit">Continue to GitHub</Button>
                    <Button asChild variant="outline">
                        <Link href={index().url}>Cancel</Link>
                    </Button>
                </form>
            </div>
        </AppLayout>
    );
}
