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

/** Where the alerts of one project go, for the setup guide. */
export type ProjectAlerts = {
    has_active_rule: boolean;
    channels: Pick<
        Channel,
        'id' | 'name' | 'type' | 'target' | 'is_active' | 'last_error'
    >[];
};

/** One input of a channel type, from `fields()` of its sender. */
export type ChannelField = {
    name: string;
    label: string;
    input: string;
    secret: boolean;
    placeholder: string | null;
};
