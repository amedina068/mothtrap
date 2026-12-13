// The pagination meta that the paginated pages send.
export type PageMeta = {
    current_page: number;
    last_page: number;
    total: number;
    from?: number | null;
    to?: number | null;
    prev_page_url: string | null;
    next_page_url: string | null;
};

export type Paginated<T> = {
    data: T[];
    meta: PageMeta;
};
