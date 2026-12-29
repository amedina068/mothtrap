const numberFormat = new Intl.NumberFormat('en-US');
const compactFormat = new Intl.NumberFormat('en-US', {
    notation: 'compact',
    maximumFractionDigits: 1,
});

export function formatNumber(value: number): string {
    return numberFormat.format(value);
}

/** `1 event`, `1,240 events`. */
export function eventCount(count: number): string {
    return `${formatNumber(count)} ${count === 1 ? 'event' : 'events'}`;
}

/** 12,400 becomes 12.4K. Numbers below 10,000 stay exact. */
export function formatCount(value: number): string {
    return value < 10000
        ? numberFormat.format(value)
        : compactFormat.format(value);
}

/**
 * The styles of a time. "relative" is a short age ("4m ago"). "local" and
 * "utc" are the full date and time ("2026-12-12 09:30:00 UTC"). "exact" is
 * the local date and time with no zone. "hour" and "day" are the labels of a chart axis, in local time.
 */
export type TimeStyle = 'relative' | 'local' | 'exact' | 'utc' | 'hour' | 'day';

/**
 * The one formatter for times. It gives an empty string for a missing or
 * bad value. A date with no time ("2026-12-12") is a calendar day, so "day"
 * does not move it into the local zone.
 */
export function formatTime(
    value: string | null | undefined,
    style: TimeStyle,
    now: number = Date.now(),
): string {
    if (!value) {
        return '';
    }

    const time = Date.parse(value);

    if (Number.isNaN(time)) {
        return '';
    }

    switch (style) {
        case 'relative':
            return relative(time, now);
        case 'local':
            return dateTime(time);
        case 'exact':
            return dateTime(time).slice(0, EXACT_LENGTH);
        case 'utc':
            return dateTime(time, 'UTC');
        case 'hour':
            return formatter('hour', {
                hour: '2-digit',
                minute: '2-digit',
                hourCycle: 'h23',
            }).format(time);
        case 'day':
            return formatter(isCalendarDay(value) ? 'day-utc' : 'day', {
                month: 'short',
                day: 'numeric',
                timeZone: isCalendarDay(value) ? 'UTC' : undefined,
            }).format(time);
    }
}

function relative(time: number, now: number): string {
    const diff = Math.round((now - time) / 1000);

    if (Math.abs(diff) < 60) {
        return 'just now';
    }

    const span = duration(Math.abs(diff));

    return diff < 0 ? `in ${span}` : `${span} ago`;
}

function duration(seconds: number): string {
    const minutes = Math.floor(seconds / 60);

    if (minutes < 60) {
        return `${minutes}m`;
    }

    const hours = Math.floor(minutes / 60);

    if (hours < 48) {
        return `${hours}h`;
    }

    const days = Math.floor(hours / 24);

    return days < 60 ? `${days}d` : `${Math.floor(days / 30)}mo`;
}

const EXACT_LENGTH = '2026-12-12 03:30:00'.length;

/** "2026-12-12 03:30:00 CST" in the local zone, or "... UTC" in UTC. */
function dateTime(time: number, timeZone?: 'UTC'): string {
    const parts = Object.fromEntries(
        formatter(timeZone ?? 'local', {
            year: 'numeric',
            month: '2-digit',
            day: '2-digit',
            hour: '2-digit',
            minute: '2-digit',
            second: '2-digit',
            hourCycle: 'h23',
            timeZone,
            timeZoneName: 'short',
        })
            .formatToParts(time)
            .map((part) => [part.type, part.value]),
    );

    return `${parts.year}-${parts.month}-${parts.day} ${parts.hour}:${parts.minute}:${parts.second} ${parts.timeZoneName}`;
}

function isCalendarDay(value: string): boolean {
    return /^\d{4}-\d{2}-\d{2}$/.test(value);
}

/**
 * A list of 100 rows formats 200 times. Each formatter is made once, on the
 * first call, so it reads the local zone of the browser at that time.
 */
const formatters = new Map<string, Intl.DateTimeFormat>();

function formatter(
    key: string,
    options: Intl.DateTimeFormatOptions,
): Intl.DateTimeFormat {
    let cached = formatters.get(key);

    if (!cached) {
        cached = new Intl.DateTimeFormat('en-US', options);
        formatters.set(key, cached);
    }

    return cached;
}

/** The hour and the minute in the zone of the browser: "3:50 PM". */
export function clockTime(milliseconds: number): string {
    return formatter('clock', { hour: 'numeric', minute: '2-digit' }).format(
        milliseconds,
    );
}

export function formatBytes(bytes: number): string {
    if (bytes < 1024) {
        return `${bytes} B`;
    }

    if (bytes < 1024 * 1024) {
        return `${(bytes / 1024).toFixed(1)} KB`;
    }

    return `${(bytes / 1024 / 1024).toFixed(2)} MB`;
}

/**
 * A value of a free-form JSON object as one line. No value gives the text
 * "null". Use `asText` when no value must show nothing.
 */
export function stringify(value: unknown): string {
    if (value === null || value === undefined) {
        return 'null';
    }

    if (typeof value === 'string') {
        return value;
    }

    return JSON.stringify(value);
}

/**
 * A value from the SDK as text, or null when there is no value (null,
 * undefined or an empty string). The SDK can send any JSON type in a
 * string field, and React cannot render an object. Unlike `stringify`,
 * no value gives null, not the text "null".
 */
export function asText(value: unknown): string | null {
    return value === null || value === undefined || value === ''
        ? null
        : stringify(value);
}
