/**
 * A channel as the server sends it. `target` has no secret part. A secret
 * value in `editable` is always null, and `set` tells if a value is stored.
 * `editable` is null for a user who cannot manage the channels.
 */
export type Channel = {
    id: number;
    type: string;
    name: string;
    is_active: boolean;
    target: string;
    editable: Record<string, { value: string | null; set: boolean }> | null;
    last_error: string | null;
    last_error_at: string | null;
    rules_count: number;
    /** The rules of the organization that do not send to the channel. */
    other_rules_count: number;
};

/** The active rules of a project whose alerts reach nobody. */
export type SilentAlerts = {
    rules: string[];
    /** These are all the active rules of the project. */
    every: boolean;
    /** The organization has a channel that can deliver. */
    has_channel: boolean;
    /** The names of the paused channels of these rules. */
    paused: string[];
    /** The names of their email channels, when the server sends no email. */
    no_email: string[];
};

export type ProjectChannel = Pick<
    Channel,
    'id' | 'name' | 'type' | 'target' | 'last_error'
>;

/** A channel that a silent rule can use. */
export type ChannelChoice = ProjectChannel & {
    /** The first project that uses the channel, and the number of others. */
    used_by: { project: string; more: number } | null;
};

/** Where the alerts of one project go. */
export type ProjectAlerts = {
    has_active_rule: boolean;
    /** The channels of the active rules that can deliver. */
    channels: ProjectChannel[];
    silent: SilentAlerts | null;
    /** The channels of the organization that a silent rule can use. */
    choices: ChannelChoice[];
};

/** One input of a channel type, from `fields()` of its sender. */
export type ChannelField = {
    name: string;
    label: string;
    input: string;
    secret: boolean;
    placeholder: string | null;
    /** The choices of a `select` input, the default first. */
    options?: { value: string; label: string }[];
};
