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
};

/** One input of a channel type, from `fields()` of its sender. */
export type ChannelField = {
    name: string;
    label: string;
    input: string;
    secret: boolean;
    placeholder: string | null;
};
