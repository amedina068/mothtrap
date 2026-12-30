import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { KeyList } from '@/components/projects/keys/KeyList';
import type { ProjectKey } from '@/types/projects';

const key: ProjectKey = {
    id: 3,
    name: 'Browser',
    kind: 'rustybar',
    public_key: `mtp_${'b'.repeat(32)}`,
    masked: false,
    scope: 'browser',
    is_active: true,
    rate_limit_per_minute: null,
    last_used_at: null,
    created_at: null,
    browser_used_at: null,
    allowed_origins: null,
};

function renderList(canManage: boolean) {
    const onEdit = vi.fn();

    render(
        <KeyList
            keys={[key]}
            canManage={canManage}
            projectRateLimit={null}
            defaultRateLimit={1000}
            onRotate={vi.fn()}
            onEdit={onEdit}
            onToggle={vi.fn()}
            busy={() => false}
        />,
    );

    return onEdit;
}

describe('KeyList', () => {
    it.each<[string, number | null, number | null, number | null, string]>([
        ['its own limit', 5000, 600, 1000, 'Limit: 5,000 events a minute.'],
        ['a limit of one', 1, 600, 1000, 'Limit: 1 event a minute.'],
        [
            'the limit of the project',
            null,
            600,
            1000,
            'Limit of the project: 600 events a minute.',
        ],
        [
            'the default limit',
            null,
            null,
            1000,
            'Default limit of the project: 1,000 events a minute.',
        ],
        [
            'no limit when the default is off',
            null,
            null,
            null,
            'No rate limit.',
        ],
    ])('shows %s', (_name, own, projectLimit, defaultLimit, text) => {
        render(
            <KeyList
                keys={[{ ...key, rate_limit_per_minute: own }]}
                canManage
                projectRateLimit={projectLimit}
                defaultRateLimit={defaultLimit}
                onRotate={vi.fn()}
                onEdit={vi.fn()}
                onToggle={vi.fn()}
                busy={() => false}
            />,
        );

        expect(screen.getByText(/limit/i)).toHaveTextContent(
            `${text} Last used never.`,
        );
    });

    it('opens the edit form of the key', () => {
        const onEdit = renderList(true);

        fireEvent.click(screen.getByRole('button', { name: 'Edit Browser' }));

        expect(onEdit).toHaveBeenCalledWith(key);
    });

    it('has no edit button for a member', () => {
        renderList(false);

        expect(
            screen.queryByRole('button', { name: 'Edit Browser' }),
        ).not.toBeInTheDocument();
    });
});

const serverKey: ProjectKey = {
    ...key,
    id: 7,
    name: 'Server key',
    kind: 'rustybar',
    public_key: `rbs_${'•'.repeat(28)}cdef`,
    masked: true,
    scope: 'server',
};

const browserKey: ProjectKey = {
    ...key,
    id: 8,
    name: 'Browser key',
    kind: 'rustybar',
    public_key: `rbp_${'c'.repeat(32)}`,
    scope: 'browser',
};

describe('KeyList with Mothtrap keys', () => {
    function renderKeys(canManage: boolean) {
        render(
            <KeyList
                keys={[serverKey, browserKey]}
                canManage={canManage}
                projectRateLimit={null}
                defaultRateLimit={1000}
                onRotate={vi.fn()}
                onEdit={vi.fn()}
                onToggle={vi.fn()}
                busy={() => false}
            />,
        );
    }

    it('shows the hint of the server key', () => {
        renderKeys(true);

        expect(
            screen.getByText(`rbs_${'•'.repeat(28)}cdef`),
        ).toBeInTheDocument();
        expect(
            screen.getByText(
                'Mothtrap shows a server key one time, when it is new. Rotate this key to see a new value.',
            ),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Rotate Server key' }),
        ).toBeInTheDocument();
    });

    it('shows the browser key with a copy button', () => {
        renderKeys(true);

        expect(
            screen.getByRole('button', { name: 'Copy the browser key' }),
        ).toBeInTheDocument();
    });

    it('gives a member a sentence and no actions', () => {
        renderKeys(false);

        expect(
            screen.getByText(
                'Mothtrap shows a server key one time, when it is new. Only an owner or an admin can rotate it.',
            ),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: /Rotate|Disable/ }),
        ).not.toBeInTheDocument();
    });

    it('shows the scope only when the name does not say it', () => {
        renderKeys(true);
        expect(screen.queryByText('server')).toBeNull();
        expect(screen.queryByText('browser')).toBeNull();
        cleanup();

        render(
            <KeyList
                keys={[{ ...browserKey, name: 'Web' }]}
                canManage
                projectRateLimit={null}
                defaultRateLimit={1000}
                onRotate={vi.fn()}
                onEdit={vi.fn()}
                onToggle={vi.fn()}
                busy={() => false}
            />,
        );
        expect(screen.getByText('browser')).toBeVisible();
    });
});

describe('KeyList with a server key from a browser page', () => {
    function renderKeys(keys: ProjectKey[]) {
        render(
            <KeyList
                keys={keys}
                canManage
                projectRateLimit={null}
                defaultRateLimit={1000}
                onRotate={vi.fn()}
                onEdit={vi.fn()}
                onToggle={vi.fn()}
                busy={() => false}
            />,
        );
    }

    it('tells the user to rotate the key', () => {
        renderKeys([
            { ...serverKey, browser_used_at: '2026-12-12T10:00:00Z' },
            browserKey,
        ]);

        const title = screen.getByText(
            /^This server key was used from a browser at .*2026.*\.$/,
        );
        expect(title.closest('[role="status"]')).toHaveTextContent(
            'Rotate it, and use the browser key in the front end.',
        );
        expect(screen.getAllByText(/used from a browser/)).toHaveLength(1);
    });

    it('shows no warning when no browser page sent the key', () => {
        renderKeys([serverKey, browserKey]);

        expect(
            screen.queryByText(/used from a browser/),
        ).not.toBeInTheDocument();
    });
});

describe('KeyList allowed origins', () => {
    const browserKey: ProjectKey = {
        ...key,
        id: 9,
        name: 'Browser key',
        kind: 'rustybar',
        public_key: `mtp_${'b'.repeat(32)}`,
        scope: 'browser',
        allowed_origins: ['https://shop.example.com', 'https://*.example.com'],
    };

    function renderKeys(keys: ProjectKey[], canManage = true) {
        const onEdit = vi.fn();
        render(
            <KeyList
                keys={keys}
                canManage={canManage}
                projectRateLimit={null}
                defaultRateLimit={1000}
                onRotate={vi.fn()}
                onEdit={onEdit}
                onToggle={vi.fn()}
                busy={() => false}
            />,
        );

        return onEdit;
    }

    it('lists the allowed origins of a browser key', () => {
        renderKeys([browserKey]);

        const list = screen.getByRole('list', {
            name: 'Allowed origins of Browser key',
        });
        expect(list).toHaveTextContent('https://shop.example.com');
        expect(list).toHaveTextContent('https://*.example.com');
    });

    it('says that each origin is allowed, with a button to change it', () => {
        const openKey = { ...browserKey, allowed_origins: [] };
        const onEdit = renderKeys([openKey]);

        expect(screen.getByText(/^Allowed origins: any\./)).toBeVisible();
        fireEvent.click(
            screen.getByRole('button', {
                name: 'Change the allowed origins of the browser key',
            }),
        );
        expect(onEdit).toHaveBeenCalledWith(openKey);
    });

    it('gives a member no button to change the origins', () => {
        renderKeys([{ ...browserKey, allowed_origins: [] }], false);

        expect(screen.getByText(/^Allowed origins: any\./)).toBeVisible();
        expect(screen.queryByRole('button', { name: /^Change/ })).toBeNull();
    });

    it('says nothing about origins for another key', () => {
        renderKeys([key]);

        expect(screen.queryByText(/Allowed origins/)).toBeNull();
    });
});
