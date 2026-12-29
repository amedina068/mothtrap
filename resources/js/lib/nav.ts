import {
    Bell,
    Bug,
    FolderKanban,
    KeyRound,
    Plug,
    Puzzle,
    Radio,
    Settings2,
    Tag,
    Users,
} from 'lucide-react';

import { index as channelsIndex } from '@/routes/channels';
import { index as integrationsIndex } from '@/routes/integrations';
import { index as membersIndex } from '@/routes/members';
import { firstEvent, index as projectsIndex } from '@/routes/projects';
import { index as alertsIndex } from '@/routes/projects/alerts';
import { index as issuesIndex } from '@/routes/projects/issues';
import { index as keysIndex } from '@/routes/projects/keys';
import { index as releasesIndex } from '@/routes/projects/releases';
import { edit as settingsEdit } from '@/routes/projects/settings';
import type { NavItem } from '@/types/navigation';
import type { Workspace, WorkspaceProject } from '@/types/projects';

const LAST_PROJECT_KEY = 'mothtrap:last-project';

/** The id of the main landmark of the shell. The skip link points to it. */
export const MAIN_ID = 'main-content';

/**
 * The pages of a project. After the first issue, the setup guide is only on
 * the Keys page, also when a person deletes all the issues. It stays in the menu while the user reads it.
 */
export function projectNav(
    { id, had_issue }: Pick<WorkspaceProject, 'id' | 'had_issue'>,
    url: string,
): NavItem[] {
    const guide = {
        title: 'Setup guide',
        href: firstEvent(id).url,
        icon: Plug,
    };

    return [
        { title: 'Issues', href: issuesIndex(id).url, icon: Bug },
        { title: 'Releases', href: releasesIndex(id).url, icon: Tag },
        { title: 'Alerts', href: alertsIndex(id).url, icon: Bell },
        ...(!had_issue || isCurrent(guide, url) ? [guide] : []),
        { title: 'Keys', href: keysIndex(id).url, icon: KeyRound },
        { title: 'Settings', href: settingsEdit(id).url, icon: Settings2 },
    ];
}

export const organizationNav: NavItem[] = [
    {
        title: 'Projects',
        href: projectsIndex().url,
        icon: FolderKanban,
        exact: true,
    },
    { title: 'Members', href: membersIndex().url, icon: Users },
    { title: 'Channels', href: channelsIndex().url, icon: Radio },
    { title: 'Integrations', href: integrationsIndex().url, icon: Puzzle },
];

/** True when `url` (the Inertia page URL) is the page of the item. */
export function isCurrent(item: NavItem, url: string): boolean {
    const path = url.split(/[?#]/)[0];

    return item.exact
        ? path === item.href
        : path === item.href || path.startsWith(`${item.href}/`);
}

/**
 * The project of the project nav: the project of the current page, else
 * the last project that the user chose, else the only project.
 */
export function pickProject(
    workspace: Workspace | null,
    lastProjectId: number | null,
): WorkspaceProject | null {
    if (!workspace) {
        return null;
    }

    return (
        workspace.project ??
        workspace.projects.find((project) => project.id === lastProjectId) ??
        (workspace.projects.length === 1 ? workspace.projects[0] : null)
    );
}

export function readLastProject(): number | null {
    try {
        const id = Number(window.localStorage.getItem(LAST_PROJECT_KEY));

        return Number.isInteger(id) && id > 0 ? id : null;
    } catch {
        return null;
    }
}

const lastProjectListeners = new Set<() => void>();

/** Calls `onChange` after each `rememberProject`. Returns the unsubscribe. */
export function subscribeLastProject(onChange: () => void): () => void {
    lastProjectListeners.add(onChange);

    return () => {
        lastProjectListeners.delete(onChange);
    };
}

export function rememberProject(id: number): void {
    try {
        window.localStorage.setItem(LAST_PROJECT_KEY, String(id));
    } catch {
        // A private window can refuse storage. The nav still works.
    }

    lastProjectListeners.forEach((onChange) => onChange());
}

export function initials(name: string): string {
    const words = name.trim().split(/\s+/).filter(Boolean);

    if (words.length === 0) {
        return '';
    }

    // A spread keeps an emoji whole. An index gives one half of it.
    const letters = words.map((word) => [...word][0]);
    const first = letters[0];

    return (
        letters.length > 1 ? first + letters[letters.length - 1] : first
    ).toUpperCase();
}
