import { formatNumber } from '@/lib/format';

/** The text for a list that does not have all the environments of a project. */
export function moreEnvironments(omitted: number): string {
    return omitted === 1
        ? 'The project has 1 more environment. The list does not show it.'
        : `The project has ${formatNumber(omitted)} more environments. The list does not show them.`;
}
