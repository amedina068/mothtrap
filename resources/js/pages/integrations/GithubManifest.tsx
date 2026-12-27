import { Head } from '@inertiajs/react';

import { Banner } from '@/components/common/Banner';
import {
    isReturnAddress,
    ReturnAddressBanner,
} from '@/components/integrations/ReturnAddressBanner';
import { Button } from '@/components/ui/button';
import { useLeaveFor, type LeaveState } from '@/hooks/use-leave-for';
import AppLayout from '@/layouts/AppLayout';
import { clockTime } from '@/lib/format';
import { index } from '@/routes/integrations';
import type { GithubPermission } from '@/types/integrations';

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
        return_url: string;
    };
    permissions: GithubPermission[];
    /** The seconds until the state of the setup expires. */
    expires_in: number;
};

/** What stopped the visit to GitHub, and what to do. */
function LeaveProblem({ state, host }: { state: LeaveState; host: string }) {
    const reload = (
        <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => window.location.reload()}
        >
            Reload the page
        </Button>
    );

    if (state === 'expired') {
        return (
            <Banner
                variant="warning"
                title="This page expired."
                action={
                    <Button asChild size="sm" variant="outline">
                        <a href={index().url}>Start again</a>
                    </Button>
                }
            >
                The setup is valid for 10 minutes. Start again from the
                Integrations page.
            </Banner>
        );
    }

    if (state === 'blocked') {
        return (
            <Banner
                variant="destructive"
                title="The browser did not open GitHub."
                action={reload}
            >
                The security rules of this page blocked {host}. Reload the page,
                then select Continue to GitHub again.
            </Banner>
        );
    }

    if (state === 'slow') {
        return (
            <Banner
                variant="warning"
                title="GitHub did not open yet."
                action={reload}
            >
                Make sure that this browser can open {host}. A browser extension
                or a proxy can block it. Then reload the page and select
                Continue to GitHub again.
            </Banner>
        );
    }

    return null;
}

function Detail({ label, children }: { label: string; children: string }) {
    return (
        <div className="grid gap-x-4 sm:grid-cols-[10rem_minmax(0,1fr)]">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="font-medium wrap-anywhere">{children}</dd>
        </div>
    );
}

/**
 * The last page before GitHub: the app, what to do on GitHub and the
 * permissions. The form posts the manifest to GitHub. The post leaves
 * Mothtrap, so it is a plain HTML form, not an Inertia visit. The CSP of this
 * document allows the GitHub host. The server loads the page as a new
 * document for that reason, and Cancel loads a new document too.
 */
export default function GithubManifest({
    action,
    manifest,
    details,
    permissions,
    expires_in,
}: GithubManifestProps) {
    // The GitHub URL has the state of the setup, so it names the setup.
    const { state, deadline, onSubmit } = useLeaveFor(expires_in, action);
    const canReturn = isReturnAddress(details.return_url);
    const { host, organization, name } = details;

    return (
        <AppLayout
            breadcrumbs={[
                { title: 'Integrations', href: index() },
                { title: 'GitHub App', href: index() },
            ]}
        >
            <Head title="Create the GitHub App" />

            <div className="flex max-w-2xl flex-col gap-8">
                <div className="flex flex-col gap-1">
                    <h1 className="text-xl font-semibold">
                        Create the GitHub App
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        Step 1 of 3. The app does not exist yet. Read this page,
                        then continue to GitHub to create it.
                    </p>
                </div>

                <ReturnAddressBanner returnUrl={details.return_url} />

                <dl className="flex flex-col gap-3 rounded-xl bg-muted/60 p-4 sm:gap-2 sm:text-sm">
                    <Detail label="App name">{name}</Detail>
                    <Detail label="Owner on GitHub">
                        {organization
                            ? `The organization ${organization}`
                            : 'Your personal account'}
                    </Detail>
                    <Detail label="GitHub host">{host}</Detail>
                    <Detail label="Webhook">
                        {details.reachable
                            ? 'On'
                            : 'Off, because GitHub cannot reach this instance. Resolve by commit uses deploys only.'}
                    </Detail>
                </dl>

                <section
                    aria-labelledby="on-github-heading"
                    className="flex flex-col gap-3"
                >
                    <h2
                        id="on-github-heading"
                        className="text-base font-semibold"
                    >
                        What to do on GitHub
                    </h2>
                    <ol className="flex list-decimal flex-col gap-2 pl-5 text-body sm:text-sm">
                        <li>
                            {organization
                                ? `Log in with an account that is an owner of ${organization}. If GitHub shows a 404 page, the account is not an owner, or the name of the organization is not correct.`
                                : 'Log in with the account that owns the repositories.'}
                        </li>
                        <li>
                            Read the app name. If GitHub says that the name is
                            taken, type another name there.
                        </li>
                        <li>
                            Select Create GitHub App. GitHub sends you back to
                            Mothtrap, which saves the keys of the app. Finish
                            before {clockTime(deadline)}.
                        </li>
                    </ol>
                    <p className="text-muted-foreground sm:text-sm">
                        If you close GitHub before you create the app, nothing
                        changes. You can start again from the Integrations page.
                    </p>
                </section>

                <section
                    aria-labelledby="permissions-heading"
                    className="flex flex-col gap-3"
                >
                    <h2
                        id="permissions-heading"
                        className="text-base font-semibold"
                    >
                        Permissions of the app
                    </h2>
                    <p className="text-muted-foreground sm:text-sm">
                        They apply only to the repositories that you select in
                        step 2.
                    </p>
                    <dl className="flex flex-col divide-y divide-border sm:text-sm">
                        {permissions.map((permission) => (
                            <div
                                key={permission.name}
                                className="grid gap-x-4 py-2 sm:grid-cols-[10rem_minmax(0,1fr)]"
                            >
                                <dt className="font-medium">
                                    {permission.name}{' '}
                                    <span className="font-normal text-muted-foreground">
                                        ({permission.access})
                                    </span>
                                </dt>
                                <dd className="text-body">
                                    {permission.reason}
                                </dd>
                            </div>
                        ))}
                    </dl>
                </section>

                <LeaveProblem state={state} host={host} />

                <form
                    method="post"
                    action={action}
                    onSubmit={onSubmit}
                    className="flex flex-wrap items-center gap-3"
                >
                    <input type="hidden" name="manifest" value={manifest} />
                    <Button
                        type="submit"
                        loading={state === 'leaving'}
                        disabled={state === 'expired' || !canReturn}
                        aria-describedby={
                            canReturn ? undefined : 'return-address-hint'
                        }
                    >
                        {state === 'leaving'
                            ? 'Opening GitHub'
                            : 'Continue to GitHub'}
                    </Button>
                    <Button asChild variant="outline">
                        <a href={index().url}>Cancel</a>
                    </Button>
                    {!canReturn && (
                        <p
                            id="return-address-hint"
                            className="text-muted-foreground sm:text-sm"
                        >
                            Open Mothtrap at the address in APP_URL to continue.
                        </p>
                    )}
                </form>
            </div>
        </AppLayout>
    );
}
