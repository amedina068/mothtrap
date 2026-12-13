/** The meta of every list. A key with no value is null. A cursor is opaque. */
export type PageMeta = {
    per_page: number;
    total: number | null;
    next_cursor: string | null;
    prev_cursor: string | null;
    from: number | null;
    to: number | null;
};

export type Page<T> = {
    data: T[];
    meta: PageMeta;
};
