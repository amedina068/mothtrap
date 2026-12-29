import { Plus } from 'lucide-react';
import type { RefObject } from 'react';
import { useRef, useState } from 'react';

import { DeleteTeamDialog } from '@/components/members/DeleteTeamDialog';
import { TeamDialog } from '@/components/members/TeamDialog';
import { Button } from '@/components/ui/button';
import { useConfirmRemoval } from '@/hooks/use-confirm-removal';
import { destroy } from '@/routes/teams';
import type { MemberRow } from '@/types/members';
import type { TeamRow } from '@/types/teams';

type TeamListProps = {
    teams: TeamRow[];
    members: MemberRow[];
    /** The page h1. It gets the focus after a delete removes the row. */
    fallbackFocus: RefObject<HTMLElement | null>;
};

/** The people of the team in the order of the members list. */
function people(team: TeamRow, members: MemberRow[]): string {
    const names = members
        .filter((member) => team.member_ids.includes(member.id))
        .map((member) => member.name);

    return names.length === 0 ? 'No people yet.' : names.join(', ');
}

/**
 * The teams of the organization. A team is for the access to a restricted
 * project. Only an owner or an admin gets the teams.
 */
export function TeamList({ teams, members, fallbackFocus }: TeamListProps) {
    // `opened` counts the opens, so each open starts a new form.
    const [form, setForm] = useState<{
        open: boolean;
        opened: number;
        team: TeamRow | null;
    }>({ open: false, opened: 0, team: null });
    const opener = useRef<HTMLElement | null>(null);
    const removal = useConfirmRemoval((team: TeamRow) => destroy(team.id));

    function show(team: TeamRow | null, button: HTMLElement): void {
        opener.current = button;
        setForm((current) => ({
            open: true,
            opened: current.opened + 1,
            team,
        }));
    }

    return (
        <section
            aria-labelledby="teams-heading"
            className="flex flex-col gap-2"
        >
            <div className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
                <div className="flex flex-col gap-1">
                    <h2
                        id="teams-heading"
                        className="font-medium text-foreground"
                    >
                        Teams
                    </h2>
                    <p className="text-muted-foreground sm:text-sm">
                        Each member sees each project, until you restrict a
                        project to some teams in its settings.
                    </p>
                </div>
                <Button
                    variant="outline"
                    className="self-start"
                    onClick={(event) => show(null, event.currentTarget)}
                >
                    <Plus aria-hidden />
                    Make a team
                </Button>
            </div>
            {teams.length > 0 && (
                <ul aria-label="Teams" className="divide-y divide-border">
                    {teams.map((team) => (
                        <li
                            key={team.id}
                            className="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between"
                        >
                            <div className="flex min-w-0 flex-col gap-1">
                                <p className="font-medium wrap-anywhere text-foreground">
                                    {team.name}
                                </p>
                                <p className="wrap-anywhere text-muted-foreground sm:text-sm">
                                    {people(team, members)}
                                </p>
                                <p className="wrap-anywhere text-muted-foreground sm:text-sm">
                                    {team.projects.length === 0
                                        ? 'No restricted project.'
                                        : `Restricted projects: ${team.projects.join(', ')}`}
                                </p>
                            </div>
                            <div className="flex shrink-0 items-center gap-2">
                                <Button
                                    variant="ghost"
                                    onClick={(event) =>
                                        show(team, event.currentTarget)
                                    }
                                >
                                    Edit{' '}
                                    <span className="sr-only">
                                        the team {team.name}
                                    </span>
                                </Button>
                                <Button
                                    variant="ghost"
                                    className="text-destructive"
                                    onClick={() => removal.ask(team)}
                                >
                                    Delete{' '}
                                    <span className="sr-only">
                                        the team {team.name}
                                    </span>
                                </Button>
                            </div>
                        </li>
                    ))}
                </ul>
            )}
            <TeamDialog
                key={form.opened}
                open={form.open}
                onOpenChange={(open) =>
                    setForm((current) => ({ ...current, open }))
                }
                team={form.team}
                members={members}
                returnFocus={() => opener.current?.focus()}
            />
            <DeleteTeamDialog
                team={removal.target}
                {...removal.dialog}
                fallbackFocus={fallbackFocus}
            />
        </section>
    );
}
