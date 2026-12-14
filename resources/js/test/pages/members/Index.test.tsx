import { act, fireEvent, render, screen, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import Index from '@/pages/members/Index';
import type { MemberRow } from '@/types/members';

type VisitOptions = {
    data?: Record<string, unknown>;
    preserveState?: boolean;
    onSuccess?: () => void;
    onError?: (errors: Record<string, string>) => void;
    onFinish?: () => void;
};

// The visits that the page sent. The test calls their callbacks.
const inertia = vi.hoisted(() => ({
    visits: [] as { url: string; method: string; options: VisitOptions }[],
}));

vi.mock('@inertiajs/react', () => ({
    Head: () => null,
    usePage: () => ({ props: { auth: { user: { id: 1 } } } }),
    router: {
        visit: (
            route: { url: string; method: string },
            options: VisitOptions,
        ) => inertia.visits.push({ ...route, options }),
    },
}));

const toast = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));

vi.mock('sonner', () => ({ toast }));

vi.mock('@/layouts/AppLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

const ana: MemberRow = {
    id: 1,
    name: 'Ana Example',
    email: 'ana@example.com',
    role: 'owner',
    joined_at: null,
};
const ben: MemberRow = {
    id: 2,
    name: 'Ben Example',
    email: 'ben@example.com',
    role: 'admin',
    joined_at: null,
};
const cleo: MemberRow = {
    id: 3,
    name: 'Cleo Example',
    email: 'cleo@example.com',
    role: 'member',
    joined_at: null,
};

function renderPage(
    members: MemberRow[],
    can = { manage: true, manageOwners: true },
): void {
    render(
        <Index
            members={members}
            invitations={[]}
            roles={['owner', 'admin', 'member']}
            can={can}
        />,
    );
}

function row(name: string): HTMLElement {
    return screen
        .getAllByRole('listitem')
        .find((item) => within(item).queryAllByText(name).length > 0)!;
}

beforeAll(() => {
    // The Radix dialog measures its size. jsdom has no ResizeObserver.
    globalThis.ResizeObserver ??= class {
        observe() {}
        unobserve() {}
        disconnect() {}
    };
});

beforeEach(() => {
    inertia.visits = [];
    toast.error.mockClear();
});

const LAST_OWNER = 'The organization must keep at least one owner.';

/** The server refuses the visit with a 422, then the visit ends. */
function refuse(visit: number, message: string): void {
    act(() => {
        inertia.visits[visit].options.onError?.({ role: message });
        inertia.visits[visit].options.onFinish?.();
    });
}

describe('members page', () => {
    it('shows names and roles, with no controls and no email for a member', () => {
        renderPage(
            [
                { ...ana, email: undefined },
                { ...cleo, email: undefined },
            ],
            { manage: false, manageOwners: false },
        );

        expect(
            screen.getByRole('heading', { level: 1, name: 'Members' }),
        ).toBeInTheDocument();
        expect(within(row('Ana Example')).getByText('Owner')).toBeVisible();
        expect(within(row('Cleo Example')).getByText('Member')).toBeVisible();
        expect(screen.queryByText(/@example\.com/)).not.toBeInTheDocument();
        expect(screen.queryByRole('combobox')).not.toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: /Remove/ }),
        ).not.toBeInTheDocument();
        expect(
            screen.getByText(
                'Only an owner or an admin can change the members.',
            ),
        ).toBeVisible();
    });

    it('marks the current user and shows the emails to an admin', () => {
        renderPage([ana, ben, cleo]);

        expect(within(row('Ana Example')).getByText('(you)')).toBeVisible();
        expect(
            within(row('Ben Example')).getByText('ben@example.com'),
        ).toBeVisible();
        expect(screen.getByText('3 people')).toBeVisible();
    });

    it('an admin cannot change or remove an owner, nor give the owner role', () => {
        renderPage([ana, ben, cleo], { manage: true, manageOwners: false });

        expect(
            within(row('Ana Example')).queryByRole('combobox'),
        ).not.toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Remove Ana Example' }),
        ).not.toBeInTheDocument();

        const role = screen.getByRole('combobox', {
            name: 'Role of Cleo Example',
        });
        expect(
            within(role)
                .getAllByRole('option')
                .map((option) => option.textContent),
        ).toEqual(['Admin', 'Member']);
    });

    it('keeps the last owner, so the owner has no role select and no Remove', () => {
        renderPage([ana, cleo]);

        const owner = row('Ana Example');
        expect(within(owner).queryByRole('combobox')).not.toBeInTheDocument();
        expect(
            within(owner).getByText(
                'The organization must keep at least one owner.',
            ),
        ).toBeVisible();
        expect(
            screen.getByRole('button', { name: 'Remove Cleo Example' }),
        ).toBeVisible();
    });

    it('changes a role in place and shows the new role while the request runs', () => {
        renderPage([ana, ben, cleo]);

        const role = screen.getByRole('combobox', {
            name: 'Role of Cleo Example',
        });
        fireEvent.change(role, { target: { value: 'admin' } });

        expect(inertia.visits).toHaveLength(1);
        expect(inertia.visits[0]).toMatchObject({
            url: '/members/3',
            method: 'patch',
            options: { data: { role: 'admin' }, preserveState: true },
        });
        expect(role).toHaveValue('admin');

        // A refused change shows the role of the props again.
        act(() => inertia.visits[0].options.onFinish?.());
        expect(
            screen.getByRole('combobox', { name: 'Role of Cleo Example' }),
        ).toHaveValue('member');
    });

    it('asks before it removes a member, and the Remove button is destructive', () => {
        renderPage([ana, ben, cleo]);

        const remove = screen.getByRole('button', {
            name: 'Remove Cleo Example',
        });
        expect(remove).toHaveClass('text-destructive');
        fireEvent.click(remove);

        const dialog = screen.getByRole('alertdialog', {
            name: 'Remove Cleo Example from the organization?',
        });
        expect(dialog).toHaveTextContent(/loses access to the projects/);
        fireEvent.click(
            within(dialog).getByRole('button', { name: 'Remove the member' }),
        );

        expect(inertia.visits).toHaveLength(1);
        expect(inertia.visits[0]).toMatchObject({
            url: '/members/3',
            method: 'delete',
            options: { preserveState: true },
        });
    });

    it('names the action "Leave the organization" for the current user', () => {
        renderPage([ana, { ...ben, role: 'owner' }]);

        fireEvent.click(
            screen.getByRole('button', { name: 'Remove Ana Example' }),
        );

        const dialog = screen.getByRole('alertdialog', {
            name: 'Leave the organization?',
        });
        expect(
            within(dialog).getByRole('button', {
                name: 'Leave the organization',
            }),
        ).toBeVisible();
    });

    it('a refused role change shows the server message and the old role', () => {
        renderPage([ana, { ...ben, role: 'owner' }]);

        const role = screen.getByRole('combobox', {
            name: 'Role of Ben Example',
        });
        fireEvent.change(role, { target: { value: 'member' } });
        expect(role).toHaveValue('member');

        refuse(0, LAST_OWNER);

        expect(toast.error).toHaveBeenCalledWith(LAST_OWNER);
        expect(
            screen.getByRole('combobox', { name: 'Role of Ben Example' }),
        ).toHaveValue('owner');
    });

    it('a refused remove keeps the dialog open, so the user can try again', () => {
        renderPage([ana, ben, cleo]);

        fireEvent.click(
            screen.getByRole('button', { name: 'Remove Cleo Example' }),
        );
        const dialog = screen.getByRole('alertdialog', {
            name: 'Remove Cleo Example from the organization?',
        });
        fireEvent.click(
            within(dialog).getByRole('button', { name: 'Remove the member' }),
        );

        refuse(0, LAST_OWNER);

        expect(toast.error).toHaveBeenCalledWith(LAST_OWNER);
        expect(
            screen.getByRole('alertdialog', {
                name: 'Remove Cleo Example from the organization?',
            }),
        ).toBeVisible();
        expect(
            within(dialog).getByRole('button', { name: 'Remove the member' }),
        ).toBeEnabled();
    });
});
