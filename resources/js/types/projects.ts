export type ProjectRef = { id: number; name: string };

export type Workspace = {
    organization: { id: number; name: string; role: string | null };
    projects: { id: number; name: string; platform: string | null }[];
    project: { id: number; name: string; platform: string | null } | null;
};

/** One choice of the platform field. */
export type PlatformOption = { value: string; label: string };

/** The fields that the new project page and the settings page share. */
export type GeneralValues = { name: string; platform: string };

/** The `project` prop of the project settings page. */
export type ProjectSettings = {
    id: number;
    name: string;
    slug: string;
    platform: string | null;
    event_retention_days: number;
    rate_limit_per_minute: number | null;
    scrub_defaults: boolean;
    scrub_rules: string[];
    grouping_version: number;
};

/** An environment of a project, from the `environments` prop. */
export type ProjectEnvironment = {
    id: number;
    name: string;
    is_hidden: boolean;
};
