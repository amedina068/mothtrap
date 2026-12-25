import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { EnvironmentList } from '@/components/projects/settings/EnvironmentList';

vi.mock('@/hooks/use-mutation', () => ({
    useMutation: () => ({ run: vi.fn(), processing: false }),
}));

const environments = [{ id: 1, name: 'production', is_hidden: false }];

describe('EnvironmentList', () => {
    it('says how many environments the list does not have', () => {
        const { rerender } = render(
            <EnvironmentList
                projectId={3}
                environments={environments}
                omitted={0}
                canUpdate
            />,
        );
        expect(
            screen.getByRole('switch', { name: 'production' }),
        ).toBeChecked();
        expect(screen.queryByText(/more environment/)).not.toBeInTheDocument();

        rerender(
            <EnvironmentList
                projectId={3}
                environments={environments}
                omitted={1200}
                canUpdate
            />,
        );
        expect(
            screen.getByText(
                'The project has 1,200 more environments. The list does not show them.',
            ),
        ).toBeInTheDocument();
    });
});
