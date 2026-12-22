import { Time } from '@/components/common/Time';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { roleLabel } from '@/lib/members';
import type { InvitationRow } from '@/types/members';

type InvitationListProps = {
    invitations: InvitationRow[];
    onRevoke: (invitation: InvitationRow) => void;
};

/**
 * The invitations that nobody accepted yet. Only an owner or an admin gets
 * them. A row holds no link: the server shows a link one time, after the
 * invite.
 */
export function InvitationList({ invitations, onRevoke }: InvitationListProps) {
    return (
        <section
            aria-labelledby="invitations-heading"
            className="flex flex-col gap-2"
        >
            <h2
                id="invitations-heading"
                className="font-medium text-foreground"
            >
                Open invitations
            </h2>
            {invitations.length === 0 ? (
                <p className="text-muted-foreground sm:text-sm">
                    No open invitations.
                </p>
            ) : (
                <ul
                    aria-label="Open invitations"
                    className="divide-y divide-border"
                >
                    {invitations.map((invitation) => (
                        <li
                            key={invitation.id}
                            className="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between"
                        >
                            <div className="flex min-w-0 flex-col gap-1">
                                <p className="flex flex-wrap items-center gap-2">
                                    <span className="min-w-0 font-medium break-all text-foreground">
                                        {invitation.email}
                                    </span>
                                    <Badge variant="secondary">
                                        {roleLabel(invitation.role)}
                                    </Badge>
                                    {invitation.expired && (
                                        <Badge
                                            variant="warning"
                                            className="inset-ring-0"
                                        >
                                            Expired
                                        </Badge>
                                    )}
                                </p>
                                <p className="flex flex-wrap gap-x-3 text-muted-foreground sm:text-sm">
                                    <span>
                                        {invitation.expired
                                            ? 'Expired '
                                            : 'Expires '}
                                        <Time value={invitation.expires_at} />
                                    </span>
                                    {invitation.invited_by && (
                                        <span className="break-words">
                                            Invited by {invitation.invited_by}
                                        </span>
                                    )}
                                </p>
                            </div>
                            <Button
                                variant="ghost"
                                className="self-start text-destructive sm:self-center"
                                onClick={() => onRevoke(invitation)}
                            >
                                Revoke{' '}
                                <span className="sr-only">
                                    the invitation for {invitation.email}
                                </span>
                            </Button>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}
