export type ProjectRef = { id: number; name: string };

export type Workspace = {
    organization: { id: number; name: string; role: string | null };
    projects: { id: number; name: string; platform: string | null }[];
    project: { id: number; name: string; platform: string | null } | null;
};
