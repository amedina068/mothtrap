import { act, fireEvent, render, screen, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import Index from '@/pages/members/Index';
import { setPageProps } from '@/test/inertia-mock';
import type { InvitationRow, MemberRow } from '@/types/members';
import type { TeamRow } from '@/types/teams';

type VisitOptions = {
    data?: Record<string, unknown>;
    preserveState?: boolean;
    onFlash?: (flash: Record<string, unknown>) => void;
    onSuccess?: () => void;
    onError?: (errors: Record<string, string>) => void;
    onFinish?: () => void;
};

// The visits that the page sent. The test calls their callbacks.
const inertia = vi.hoisted(() => ({
    visits: [] as { url: string; method: string; options: VisitOptions }[],
}));

// The shared mock gives Head and usePage (user 1 is signed in).
vi.mock('@inertiajs/react', async () => {
    const { useState } = await import('react');

    return {
        ...(await import('@/test/inertia-mock')),
        router: {
            visit: (
                route: { url: string; method: string },
                options: VisitOptions,
            ) => inertia.visits.push({ ...route, options }),
        },
        // The invite form. A submit is a visit with the form data.
        useForm: <T extends Record<string, unknown>>(initial: T) => {
            const [data, setAll] = useState(initial);

            return {
                data,
                errors: {},
                processing: false,
                setData: (key: string, value: unknown) =>
                    setAll((current) => ({ ...current, [key]: value })),
                reset: () => {},
                submit: (
                    route: { url: string; method: string },
                    options: VisitOptions,
                ) =>
                    inertia.visits.push({
                        ...route,
                        options: { ...options, data },
                    }),
            };
        },
    };
});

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

const ivy: InvitationRow = {
    id: 7,
    email: 'ivy@example.com',
    role: 'admin',
    expires_at: '2099-01-01T00:00:00Z',
    expired: false,
    invited_by: 'Ana Example',
};
const old: InvitationRow = {
    id: 8,
    email: 'old@example.com',
    role: 'member',
    expires_at: '2020-01-01T00:00:00Z',
    expired: true,
    invited_by: null,
};

function renderPage(
    members: MemberRow[],
    can = { manage: true, manageOwners: true },
    invitations: InvitationRow[] = [],
    teams: TeamRow[] = [],
): void {
    render(
        <Index
            members={members}
            invitations={invitations}
            teams={teams}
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
        expect(
            screen.queryByRole('form', { name: 'Invite a person' }),
        ).not.toBeInTheDocument();
        expect(
            screen.queryByRole('heading', { name: 'Open invitations' }),
        ).not.toBeInTheDocument();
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

    it('lists the open invitations and marks an expired one', () => {
        renderPage([ana], undefined, [ivy, old]);

        const list = screen.getByRole('list', { name: 'Open invitations' });
        const [first, second] = within(list).getAllByRole('listitem');
        expect(first).toHaveTextContent('ivy@example.com');
        expect(first).toHaveTextContent('Admin');
        expect(first).toHaveTextContent(/Expires in/);
        expect(first).toHaveTextContent('Invited by Ana Example');
        expect(second).toHaveTextContent('Expired');
        expect(second).toHaveTextContent(/Expired .* ago/);
    });

    it('says when no invitation is open', () => {
        renderPage([ana]);

        expect(screen.getByText('No open invitations.')).toBeVisible();
    });

    it('asks before it revokes an invitation, with a destructive button', () => {
        renderPage([ana], undefined, [ivy]);

        const revoke = screen.getByRole('button', {
            name: 'Revoke the invitation for ivy@example.com',
        });
        expect(revoke).toHaveClass('text-destructive');
        fireEvent.click(revoke);

        const dialog = screen.getByRole('alertdialog', {
            name: 'Revoke the invitation for ivy@example.com?',
        });
        fireEvent.click(
            within(dialog).getByRole('button', {
                name: 'Revoke the invitation',
            }),
        );

        expect(inertia.visits).toHaveLength(1);
        expect(inertia.visits[0]).toMatchObject({
            url: '/members/invitations/7',
            method: 'delete',
            options: { preserveState: true },
        });
    });

    it('a new link clears the old link before the result shows', () => {
        renderPage([ana]);

        const form = screen.getByRole('form', { name: 'Invite a person' });
        const email = within(form).getByLabelText('Email address');
        const submit = within(form).getByRole('button', {
            name: 'Make a link',
        });
        const link = (address: string) => ({
            invitation: {
                email: address,
                url: `https://mothtrap.example.com/invitations/${address}`,
                // Three days and one minute from now.
                expires_at: new Date(
                    Date.now() + 3 * 86_400_000 + 60_000,
                ).toISOString(),
            },
        });

        fireEvent.change(email, { target: { value: 'una@example.com' } });
        fireEvent.click(submit);
        expect(inertia.visits[0]).toMatchObject({
            url: '/members/invitations',
            method: 'post',
            options: { data: { email: 'una@example.com', role: 'member' } },
        });
        act(() => inertia.visits[0].options.onFlash?.(link('una@example.com')));
        expect(
            screen.getByText('Send this link to una@example.com.'),
        ).toBeVisible();
        expect(
            screen.getByRole('button', { name: 'Copy the invitation link' }),
        ).toBeVisible();
        // The expiry comes from the server, not from a fixed text.
        expect(
            screen.getByText(/The link works one time and expires/),
        ).toHaveTextContent(
            'The link works one time and expires in 3d. To get a new link, make a new invitation.',
        );
        expect(
            screen.getByText(
                'https://mothtrap.example.com/invitations/una@example.com',
            ),
        ).toBeVisible();

        fireEvent.click(submit);
        expect(screen.queryByText(/Send this link to/)).not.toBeInTheDocument();

        act(() => inertia.visits[1].options.onFlash?.(link('vic@example.com')));
        expect(
            screen.getByText('Send this link to vic@example.com.'),
        ).toBeVisible();
    });

    it('shows the link one time, and Done removes it and moves the focus to the h1', () => {
        renderPage([ana]);

        const form = screen.getByRole('form', { name: 'Invite a person' });
        fireEvent.change(within(form).getByLabelText('Email address'), {
            target: { value: 'una@example.com' },
        });
        fireEvent.click(
            within(form).getByRole('button', { name: 'Make a link' }),
        );
        act(() =>
            inertia.visits[0].options.onFlash?.({
                invitation: {
                    email: 'una@example.com',
                    url: 'https://mothtrap.example.com/invitations/secret-token',
                    expires_at: '2099-01-01T00:00:00Z',
                },
            }),
        );

        expect(screen.getByText(/Mothtrap shows it one time\./)).toBeVisible();
        fireEvent.click(screen.getByRole('button', { name: 'Done' }));

        expect(screen.queryByText(/secret-token/)).not.toBeInTheDocument();
        expect(screen.queryByText(/Send this link to/)).not.toBeInTheDocument();
        expect(
            screen.getByRole('heading', { level: 1, name: 'Members' }),
        ).toHaveFocus();
    });

    it('ignores a flash with no invitation', () => {
        renderPage([ana]);

        const form = screen.getByRole('form', { name: 'Invite a person' });
        fireEvent.click(
            within(form).getByRole('button', { name: 'Make a link' }),
        );
        act(() =>
            inertia.visits[0].options.onFlash?.({
                toast: { type: 'success', message: 'Saved.' },
            }),
        );

        expect(screen.queryByText(/Send this link to/)).not.toBeInTheDocument();
    });
});

describe('the name of the organization', () => {
    it('is a form for an owner only', () => {
        setPageProps({ workspace: { organization: { name: 'Acme' } } });
        renderPage([ana]);

        fireEvent.change(screen.getByLabelText('Organization name'), {
            target: { value: 'Acme Shop' },
        });
        fireEvent.click(screen.getByRole('button', { name: 'Save the name' }));
        expect(inertia.visits).toMatchObject([
            {
                url: '/organization',
                method: 'patch',
                options: { data: { name: 'Acme Shop' } },
            },
        ]);
    });

    it('is not on the page of an admin', () => {
        setPageProps({ workspace: { organization: { name: 'Acme' } } });
        renderPage([ana], { manage: true, manageOwners: false });

        expect(
            screen.queryByLabelText('Organization name'),
        ).not.toBeInTheDocument();
    });
});

describe('the teams', () => {
    const payments: TeamRow = {
        id: 5,
        name: 'Payments',
        member_ids: [3, 2],
        projects: ['Checkout', 'Billing'],
    };
    const mobile: TeamRow = {
        id: 6,
        name: 'Mobile',
        member_ids: [],
        projects: [],
    };
    const everyone = { manage: true, manageOwners: true };

    it('shows the people and the restricted projects of each team', () => {
        renderPage([ana, ben, cleo], everyone, [], [mobile, payments]);

        expect(row('Payments')).toHaveTextContent('Ben Example, Cleo Example');
        expect(row('Payments')).toHaveTextContent(
            'Restricted projects: Checkout, Billing',
        );
        expect(row('Mobile')).toHaveTextContent('No people yet.');
        expect(row('Mobile')).toHaveTextContent('No restricted project.');
    });

    it('hides the teams from a member', () => {
        renderPage([ana, cleo], { manage: false, manageOwners: false });

        expect(
            screen.queryByRole('heading', { name: 'Teams' }),
        ).not.toBeInTheDocument();
    });

    it('makes a team with the people that the user selects', () => {
        renderPage([ana, ben, cleo], everyone);

        fireEvent.click(screen.getByRole('button', { name: 'Make a team' }));
        const dialog = within(screen.getByRole('dialog'));
        fireEvent.change(dialog.getByLabelText('Name'), {
            target: { value: 'Search' },
        });
        fireEvent.click(dialog.getByRole('checkbox', { name: /Cleo/ }));
        fireEvent.click(dialog.getByRole('button', { name: 'Make the team' }));

        expect(inertia.visits).toHaveLength(1);
        expect(inertia.visits[0]).toMatchObject({
            url: '/teams',
            method: 'post',
            options: { data: { name: 'Search', member_ids: [3] } },
        });
    });

    it('starts the form of each team with its saved values', () => {
        renderPage([ana, ben, cleo], everyone, [], [mobile, payments]);

        fireEvent.click(
            screen.getByRole('button', { name: 'Edit the team Payments' }),
        );
        let dialog = within(screen.getByRole('dialog'));
        expect(dialog.getByLabelText('Name')).toHaveValue('Payments');
        expect(dialog.getByRole('checkbox', { name: /Ben/ })).toBeChecked();
        expect(dialog.getByRole('checkbox', { name: /Ana/ })).not.toBeChecked();
        fireEvent.click(dialog.getByRole('checkbox', { name: /Ben/ }));
        fireEvent.click(dialog.getByRole('button', { name: 'Save the team' }));

        expect(inertia.visits[0]).toMatchObject({
            url: '/teams/5',
            method: 'patch',
            options: { data: { name: 'Payments', member_ids: [3] } },
        });
        act(() => inertia.visits[0]!.options.onSuccess?.());
        expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

        fireEvent.click(
            screen.getByRole('button', { name: 'Edit the team Mobile' }),
        );
        dialog = within(screen.getByRole('dialog'));
        expect(dialog.getByLabelText('Name')).toHaveValue('Mobile');
        expect(
            dialog.getByRole('checkbox', { name: /Cleo/ }),
        ).not.toBeChecked();
    });

    it('names the projects that the people lose before a delete', () => {
        renderPage([ana, ben, cleo], everyone, [], [payments]);

        fireEvent.click(
            screen.getByRole('button', { name: 'Delete the team Payments' }),
        );
        const dialog = screen.getByRole('alertdialog');
        expect(dialog).toHaveTextContent(
            'They can no longer see Checkout, Billing, unless another of their teams can.',
        );
        fireEvent.click(
            within(dialog).getByRole('button', { name: 'Delete the team' }),
        );

        expect(inertia.visits[0]).toMatchObject({
            url: '/teams/5',
            method: 'delete',
        });
    });
});
