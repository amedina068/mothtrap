import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { KeyList } from '@/components/projects/keys/KeyList';
import type { ProjectKey } from '@/types/projects';

const key: ProjectKey = {
    id: 3,
    name: 'Browser',
    kind: 'rollbar',
    public_key: 'b'.repeat(32),
    masked: false,
    scope: 'post_client_item',
    is_active: true,
    rate_limit_per_minute: null,
    last_used_at: null,
    created_at: null,
    dsn: null,
    browser_used_at: null,
    allowed_origins: null,
};

function renderList(canManage: boolean) {
    const onEdit = vi.fn();

    render(
        <KeyList
            keys={[key]}
            canManage={canManage}
            onRotate={vi.fn()}
            onEdit={onEdit}
            onToggle={vi.fn()}
            onReveal={vi.fn()}
            busy={() => false}
        />,
    );

    return onEdit;
}

describe('KeyList', () => {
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
    function renderKeys(canManage: boolean, headingLevel?: 3 | 4) {
        render(
            <KeyList
                keys={[serverKey, browserKey]}
                headingLevel={headingLevel}
                canManage={canManage}
                onRotate={vi.fn()}
                onEdit={vi.fn()}
                onToggle={vi.fn()}
                onReveal={vi.fn()}
                busy={() => false}
            />,
        );
    }

    it('shows the hint of the server key and no Reveal', () => {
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
            screen.queryByRole('button', { name: /^Reveal/ }),
        ).not.toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Rotate Server key' }),
        ).toBeInTheDocument();
    });

    it('shows the browser key with a copy button', () => {
        renderKeys(true);

        expect(
            screen.getByRole('button', { name: 'Copy the key Browser key' }),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Reveal Browser key' }),
        ).not.toBeInTheDocument();
    });

    it('gives a member a sentence and no actions', () => {
        renderKeys(false);

        expect(
            screen.getByText(
                'Mothtrap shows a server key one time, when it is new. Only an owner or an admin can rotate it.',
            ),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: /Rotate|Disable|Reveal/ }),
        ).not.toBeInTheDocument();
    });

    it('uses the heading level of the section', () => {
        renderKeys(true, 4);

        expect(
            screen.getByRole('heading', { level: 4, name: 'Server key' }),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('heading', { level: 3 }),
        ).not.toBeInTheDocument();
    });
});

describe('KeyList with a server key from a browser page', () => {
    function renderKeys(keys: ProjectKey[]) {
        render(
            <KeyList
                keys={keys}
                canManage
                onRotate={vi.fn()}
                onEdit={vi.fn()}
                onToggle={vi.fn()}
                onReveal={vi.fn()}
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

    function renderKeys(keys: ProjectKey[]) {
        render(
            <KeyList
                keys={keys}
                canManage
                onRotate={vi.fn()}
                onEdit={vi.fn()}
                onToggle={vi.fn()}
                onReveal={vi.fn()}
                busy={() => false}
            />,
        );
    }

    it('lists the allowed origins of a browser key', () => {
        renderKeys([browserKey]);

        const list = screen.getByRole('list', {
            name: 'Allowed origins of Browser key',
        });
        expect(list).toHaveTextContent('https://shop.example.com');
        expect(list).toHaveTextContent('https://*.example.com');
    });

    it('warns when a browser key accepts each origin', () => {
        renderKeys([{ ...browserKey, allowed_origins: [] }]);

        expect(
            screen.getByText(
                'This browser key accepts events from each website.',
            ),
        ).toBeInTheDocument();
    });

    it('says nothing about origins for another key', () => {
        renderKeys([key]);

        expect(
            screen.queryByText(
                'This browser key accepts events from each website.',
            ),
        ).not.toBeInTheDocument();
    });
});
