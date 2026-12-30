import { afterEach, describe, expect, it, vi } from 'vitest';

import {
    initials,
    isCurrent,
    organizationNav,
    pickProject,
    projectNav,
    readLastProject,
    rememberProject,
    subscribeLastProject,
} from '@/lib/nav';
import type { Workspace } from '@/types/projects';

const storefront = {
    id: 1,
    name: 'Storefront',
    platform: 'php',
    had_issue: true,
};
const api = { id: 2, name: 'API', platform: null, had_issue: false };

function workspace(overrides: Partial<Workspace> = {}): Workspace {
    return {
        organization: { id: 1, name: 'Example Inc', role: 'owner' },
        projects: [api, storefront],
        project: null,
        ...overrides,
    };
}

describe('projectNav', () => {
    it('lists the project pages in order, with the setup guide', () => {
        expect(
            projectNav({ id: 7, had_issue: false }, '/projects/7/keys').map(
                (item) => [item.title, item.href],
            ),
        ).toEqual([
            ['Issues', '/projects/7/issues'],
            ['Releases', '/projects/7/releases'],
            ['Alerts', '/projects/7/alerts'],
            ['Setup guide', '/projects/7/first-event'],
            ['Keys', '/projects/7/keys'],
            ['Settings', '/projects/7/settings'],
        ]);
    });

    it('has no setup guide after the first issue, except on the guide', () => {
        const titles = (url: string) =>
            projectNav({ id: 7, had_issue: true }, url).map(
                (item) => item.title,
            );

        expect(titles('/projects/7/issues')).not.toContain('Setup guide');
        expect(titles('/projects/7/first-event')).toContain('Setup guide');
    });
});

describe('organizationNav', () => {
    it('lists the organization pages', () => {
        expect(organizationNav.map((item) => [item.title, item.href])).toEqual([
            ['Projects', '/projects'],
            ['Members', '/members'],
            ['Channels', '/channels'],
            ['Integrations', '/integrations'],
        ]);
    });
});

describe('isCurrent', () => {
    const issues = projectNav({ id: 7, had_issue: false }, '/')[0];
    const projects = organizationNav[0];

    it('matches the page and its child pages', () => {
        expect(isCurrent(issues, '/projects/7/issues')).toBe(true);
        expect(isCurrent(issues, '/projects/7/issues/42')).toBe(true);
        expect(isCurrent(issues, '/projects/7/issues?status=resolved')).toBe(
            true,
        );
        expect(isCurrent(issues, '/projects/7/issues-old')).toBe(false);
        expect(isCurrent(issues, '/projects/8/issues')).toBe(false);
    });

    it('matches an exact item only on its own page', () => {
        expect(isCurrent(projects, '/projects')).toBe(true);
        expect(isCurrent(projects, '/projects?page=2')).toBe(true);
        expect(isCurrent(projects, '/projects/7/issues')).toBe(false);
        expect(isCurrent(projects, '/projects/create')).toBe(false);
    });
});

describe('pickProject', () => {
    it('uses the project of the current page first', () => {
        expect(pickProject(workspace({ project: api }), 1)).toEqual(api);
    });

    it('uses the last project when the page has no project', () => {
        expect(pickProject(workspace(), 1)).toEqual(storefront);
    });

    it('ignores a last project that is not in the organization', () => {
        expect(pickProject(workspace(), 99)).toBeNull();
    });

    it('uses the only project when there is no last project', () => {
        expect(
            pickProject(workspace({ projects: [storefront] }), null),
        ).toEqual(storefront);
    });

    it('returns no project for no workspace or no projects', () => {
        expect(pickProject(null, 1)).toBeNull();
        expect(pickProject(workspace({ projects: [] }), null)).toBeNull();
    });
});

describe('the last project', () => {
    afterEach(() => window.localStorage.clear());

    it('is saved and read back', () => {
        expect(readLastProject()).toBeNull();
        rememberProject(2);
        expect(readLastProject()).toBe(2);
    });

    it('tells each subscriber when it changes', () => {
        const onChange = vi.fn();
        const unsubscribe = subscribeLastProject(onChange);

        rememberProject(3);
        expect(onChange).toHaveBeenCalledTimes(1);

        unsubscribe();
        rememberProject(4);
        expect(onChange).toHaveBeenCalledTimes(1);
    });

    it('ignores a value that is not a project id', () => {
        window.localStorage.setItem('mothtrap:last-project', 'abc');
        expect(readLastProject()).toBeNull();
        window.localStorage.setItem('mothtrap:last-project', '-3');
        expect(readLastProject()).toBeNull();
    });
});

describe('initials', () => {
    it('takes the first letter of the first and the last name', () => {
        expect(initials('Ada Lovelace')).toBe('AL');
        expect(initials('Grace Brewster Hopper')).toBe('GH');
        expect(initials('ada')).toBe('A');
        expect(initials('🚀 Bot')).toBe('🚀B');
        expect(initials('  ')).toBe('');
    });
});
