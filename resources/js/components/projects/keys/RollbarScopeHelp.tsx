/** QA-non-technical-6: what the two Rollbar token scopes mean. */
export function RollbarScopeHelp() {
    return (
        <dl className="grid gap-x-3 gap-y-1 sm:grid-cols-[auto_1fr]">
            <dt className="font-mono text-[0.8125rem] text-foreground">
                post_server_item
            </dt>
            <dd>
                A server token for rollbar-php, rollbar-laravel and pyrollbar.
                Keep it secret. This page masks it.
            </dd>
            <dt className="font-mono text-[0.8125rem] text-foreground">
                post_client_item
            </dt>
            <dd>
                A browser token for rollbar.js. It is not secret, because each
                visitor of your site can read it.
            </dd>
        </dl>
    );
}
