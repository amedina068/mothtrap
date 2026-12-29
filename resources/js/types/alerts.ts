export type AlertTrigger = 'new_issue' | 'regression' | 'threshold';

export type AlertRule = {
    id: number;
    name: string;
    trigger: AlertTrigger;
    threshold_count: number | null;
    threshold_window_minutes: number | null;
    environment: string | null;
    min_level: string | null;
    cooldown_minutes: number;
    is_active: boolean;
    last_fired_at: string | null;
    channel_ids: number[];
};

// A notification channel as the alert rules page shows it.
export type AlertChannel = {
    id: number;
    name: string;
    type: string;
    is_active: boolean;
    /** Why the last send failed. Null after a send that worked. */
    last_error: string | null;
    last_error_at: string | null;
};
