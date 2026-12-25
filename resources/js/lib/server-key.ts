import type { ServerToken } from '@/types/projects';

/**
 * The new server key of the project from the `server_token` flash, or null.
 * The next page of any tab gets the flash, so a page ignores the key of
 * another project.
 */
export function flashedServerKey(
    flash: unknown,
    projectId: number,
): ServerToken | null {
    const token = (flash as { server_token?: ServerToken } | null | undefined)
        ?.server_token;

    return token?.project_id === projectId ? token : null;
}
