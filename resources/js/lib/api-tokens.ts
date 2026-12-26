/** What each product ability of an API token opens. */
export const ABILITY_HELP: Record<string, string> = {
    'issues:read': 'Read issues, events and comments.',
    'issues:write': 'Change, assign and comment on issues.',
    'issues:delete':
        'Delete issues with their events, and stop a discard. You cannot undo a delete. Do not give it to an AI agent.',
    'projects:read': 'Read projects.',
    'projects:write': 'Create and change projects.',
    'releases:read': 'Read releases, deploys and source maps.',
    'releases:write': 'Upload and remove source maps.',
};

/** The label of an expiry choice of the server, for example "90d" or "never". */
export function expiryLabel(expiry: string): string {
    if (expiry === 'never') {
        return 'No expiry';
    }

    const days = Number.parseInt(expiry, 10);

    return days === 365 ? '1 year' : `${days} days`;
}
