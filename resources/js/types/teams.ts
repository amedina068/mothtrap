export type TeamRow = {
    id: number;
    name: string;
    member_ids: number[];
    /** The names of the restricted projects that the team can see. */
    projects: string[];
};

/** A team as a choice in the settings of a project. */
export type TeamChoice = {
    id: number;
    name: string;
    /** The number of members. */
    members: number;
    selected: boolean;
};

/** Who can see a project. */
export type ProjectAccess = {
    /** False: each member of the organization can see the project. */
    is_restricted: boolean;
    /** A person who cannot change the project gets the selected teams only. */
    teams: TeamChoice[];
};
