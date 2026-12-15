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
