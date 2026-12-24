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
                    { reason: 'project_limit', count: 1240 },
                    { reason: 'invalid', count: 1 },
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

    it('tells a member to ask an admin', () => {
        render(
            <LossNotice
                projectId={7}
                losses={[{ reason: 'key_limit', count: 5 }]}
                canManage={false}
            />,
        );

        expect(screen.queryByRole('link')).not.toBeInTheDocument();
        expect(screen.getByRole('status')).toHaveTextContent(
            'Ask an admin to change a limit.',
        );
    });
});
