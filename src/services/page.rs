//! The one page shape of every list, as `App\Support\Page` in the PHP app: `{data, meta}`. A key
//! of `meta` with no value is null. The cursor of an offset page is the page number as a string.

use laravel::pagination::Paginator;
use serde::Serialize;

/// The page size of the web lists.
pub const PER_PAGE: u64 = 25;

#[derive(Debug, Clone, Serialize)]
pub struct Page<T> {
    pub data: Vec<T>,
    pub meta: PageMeta,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PageMeta {
    pub per_page: u64,
    pub total: Option<u64>,
    pub next_cursor: Option<String>,
    pub prev_cursor: Option<String>,
    pub from: Option<u64>,
    pub to: Option<u64>,
}

/// A page of a query with a total, as `Page::fromOffset`. `data` replaces the rows of the
/// paginator, for example with a summary of each row.
pub fn from_offset<R, T>(paginator: &Paginator<R>, data: Vec<T>) -> Page<T> {
    let page = paginator.current_page();
    let per_page = paginator.per_page();
    let count = data.len() as u64;
    let from = (count > 0).then(|| (page - 1) * per_page + 1);

    Page {
        meta: PageMeta {
            per_page,
            total: Some(paginator.total()),
            next_cursor: paginator.has_more_pages().then(|| (page + 1).to_string()),
            prev_cursor: (page > 1).then(|| (page - 1).min(paginator.last_page().max(1)).to_string()),
            from,
            to: from.map(|from| from + count - 1),
        },
        data,
    }
}
