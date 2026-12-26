import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { LossNotice } from '@/components/issues/list/LossNotice';

describe('LossNotice', () => {
    it('shows nothing when no event was lost', () => {
        const { container } = render(
            <LossNotice projectId={7} losses={[]} canManage />,
        );

        expect(container).toBeEmptyDOMElement();
    });

    it('shows the count, the reason and the next action', () => {
        render(
            <LossNotice
                projectId={7}
                losses={[
                    {
                        reason: 'project_limit',
                        count: 1240,
                        last_at: '2026-12-12T08:30:00Z',
                        fix: 'Fix the errors that repeat, or increase the limit.',
                    },
                    {
                        reason: 'invalid',
                        count: 1,
                        last_at: '2026-12-12T09:30:00Z',
                        fix: 'Update the SDK of the app.',
                    },
                ]}
                canManage
            />,
        );

        const notice = screen.getByRole('status');
        expect(notice).toHaveTextContent(
            'Mothtrap refused at least 1,241 events in the last 24 hours.',
        );
        expect(notice).toHaveTextContent(
            '1,240 events were over the rate limit of the project.',
        );
        expect(notice).toHaveTextContent(
            '1 event was not valid. Update the SDK of the app.',
        );
        expect(
            screen.getByRole('link', { name: 'Open the project settings' }),
        ).toHaveAttribute('href', '/projects/7/settings');
    });

    it('shows the time of the last loss, and says that the number can be higher', () => {
        const { container } = render(
            <LossNotice
                projectId={7}
                losses={[
                    {
                        reason: 'project_limit',
                        count: 9,
                        last_at: '2026-12-12T09:30:00Z',
                        fix: 'Fix the errors that repeat, or increase the limit.',
                    },
                    {
                        reason: 'invalid',
                        count: 1,
                        last_at: '2026-12-12T07:00:00Z',
                        fix: 'Update the SDK of the app.',
                    },
                ]}
                canManage
            />,
        );

        expect(container.querySelector('time')).toHaveAttribute(
            'datetime',
            '2026-12-12T09:30:00.000Z',
        );
        expect(screen.getByRole('status')).toHaveTextContent(
            'The real number can be higher, because an SDK drops events while it waits after a refusal.',
        );
    });

    it('shows the fix of the server', () => {
        render(
            <LossNotice
                projectId={7}
                losses={[
                    {
                        reason: 'server_busy',
                        count: 5,
                        last_at: '2026-12-12T09:30:00Z',
                        fix: 'Do this.',
                    },
                ]}
                canManage
            />,
        );

        expect(screen.getByRole('status')).toHaveTextContent(
            '5 events were refused because the server had too much work. Do this.',
        );
    });

    it('tells a member to ask an admin', () => {
        render(
            <LossNotice
                projectId={7}
                losses={[
                    {
                        reason: 'key_limit',
                        count: 5,
                        last_at: '2026-12-12T09:30:00Z',
                        fix: 'Fix the errors that repeat, or increase the limit of the key.',
                    },
                ]}
                canManage={false}
            />,
        );

        expect(screen.queryByRole('link')).not.toBeInTheDocument();
        expect(screen.getByRole('status')).toHaveTextContent(
            'Ask an admin to change a limit.',
        );
    });
});
