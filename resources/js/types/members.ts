// A user as a reference, for example the assignee of an issue.
export type Member = { id: number; name: string };

export type MemberRow = {
    id: number;
    name: string;
    // Only an owner or an admin gets the email.
    email?: string;
    role: string;
    joined_at: string | null;
};

export type InvitationRow = {
    id: number;
    email: string;
    role: string;
    expires_at: string;
    expired: boolean;
    invited_by: string | null;
};

// The flash of a new invitation. The server shows the link one time.
export type InvitationLink = {
    email: string;
    url: string;
    /** An ISO 8601 time in UTC. */
    expires_at: string;
};
