//! The one page shape of every list: `{data, meta}`. A key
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

/// The page size of the REST API and the MCP tools when the caller sends none.
pub const API_PER_PAGE: u64 = 25;

/// The largest page size of the REST API and the MCP tools.
pub const MAX_PER_PAGE: u64 = 100;

/// The message of a cursor that this app did not sign, or of another sort.
pub const BAD_CURSOR: &str = "The cursor is not valid. Send the next_cursor or prev_cursor value of the last page, with the same filters and sort.";

/// The page size from `per_page`: from 1 to 100, and 25 when it is not a number, as
/// `Page::perPage`. A decimal number keeps its integer part.
pub fn per_page(value: Option<&str>) -> u64 {
    let Some(text) = value.map(str::trim).filter(|text| !text.is_empty()) else {
        return API_PER_PAGE;
    };

    match text.parse::<f64>() {
        Ok(number) if number.is_finite() => (number.trunc().clamp(1.0, MAX_PER_PAGE as f64)) as u64,
        _ => API_PER_PAGE,
    }
}

pub use keyset::{BadCursor, CursorPage, CursorValue, Keyset, Order};

mod keyset {
    //! Keyset pages with the signed cursors of `App\Support\Page`.
    //!
    //! A cursor is `<base64url JSON>.<32 hex HMAC>`. The JSON holds the value of each ordered
    //! column of one row and `_pointsToNextItems`, as a Laravel cursor. The HMAC is SHA-256 of
    //! `page-cursor|<base64url JSON>` with `APP_KEY` as the key. A changed cursor, or a cursor of
    //! another sort, is a `BadCursor`.
    //!
    //! The query binds each time as a `civil::DateTime` in UTC, so the compare also works on the
    //! `YYYY-MM-DD HH:MM:SS` text that the ingest writes on SQLite.

    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use laravel::db::{self, Builder, FromRow, col};
    use laravel::time::{Timestamp, civil};
    use serde_json::{Map, Value};

    use super::{Page, PageMeta};
    use crate::support::{crypto, utc};

    /// The time format of a time in a cursor, as Carbon writes it.
    const TIME_FORMAT: &str = "%Y-%m-%d %H:%M:%S";

    /// The kind of value of an ordered column.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Integer,
        Time,
        Text,
    }

    /// One ordered column: the column of the SQL, the key in the cursor, and the direction. The key
    /// is also the name of the column in the row.
    #[derive(Debug, Clone, Copy)]
    pub struct Order {
        column: &'static str,
        key: &'static str,
        descending: bool,
        kind: Kind,
    }

    impl Order {
        pub const fn integer(column: &'static str, key: &'static str, descending: bool) -> Self {
            Self {
                column,
                key,
                descending,
                kind: Kind::Integer,
            }
        }

        pub const fn time(column: &'static str, key: &'static str, descending: bool) -> Self {
            Self {
                column,
                key,
                descending,
                kind: Kind::Time,
            }
        }

        pub const fn text(column: &'static str, key: &'static str, descending: bool) -> Self {
            Self {
                column,
                key,
                descending,
                kind: Kind::Text,
            }
        }
    }

    /// The value of an ordered column of one row.
    #[derive(Debug, Clone, PartialEq)]
    pub enum CursorValue {
        Integer(i64),
        Time(civil::DateTime),
        Text(String),
    }

    impl CursorValue {
        pub fn time(time: Timestamp) -> Self {
            Self::Time(utc::civil(time))
        }

        fn to_json(&self) -> Value {
            match self {
                Self::Integer(value) => Value::from(*value),
                Self::Time(value) => Value::from(value.strftime(TIME_FORMAT).to_string()),
                Self::Text(value) => Value::from(value.clone()),
            }
        }

        fn condition(&self, column: &'static str, operator: Operator) -> db::Condition {
            let column = col(column);

            match (self, operator) {
                (Self::Integer(value), Operator::Less) => column.lt(*value),
                (Self::Integer(value), Operator::Greater) => column.gt(*value),
                (Self::Integer(value), Operator::Equal) => column.eq(*value),
                (Self::Integer(value), Operator::LessOrEqual) => column.le(*value),
                (Self::Integer(value), Operator::GreaterOrEqual) => column.ge(*value),
                (Self::Time(value), Operator::Less) => column.lt(*value),
                (Self::Time(value), Operator::Greater) => column.gt(*value),
                (Self::Time(value), Operator::Equal) => column.eq(*value),
                (Self::Time(value), Operator::LessOrEqual) => column.le(*value),
                (Self::Time(value), Operator::GreaterOrEqual) => column.ge(*value),
                (Self::Text(value), Operator::Less) => column.lt(value.clone()),
                (Self::Text(value), Operator::Greater) => column.gt(value.clone()),
                (Self::Text(value), Operator::Equal) => column.eq(value.clone()),
                (Self::Text(value), Operator::LessOrEqual) => column.le(value.clone()),
                (Self::Text(value), Operator::GreaterOrEqual) => column.ge(value.clone()),
            }
        }
    }

    #[derive(Clone, Copy)]
    enum Operator {
        Less,
        Greater,
        Equal,
        LessOrEqual,
        GreaterOrEqual,
    }

    /// The ordered columns of a list. The last column must be unique, for example the id.
    #[derive(Debug, Clone)]
    pub struct Keyset {
        orders: Vec<Order>,
    }

    /// A cursor that this app did not sign, or of another sort.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct BadCursor;

    /// One keyset page: the rows and the cursors of the next and the previous page.
    #[derive(Debug, Clone)]
    pub struct CursorPage<T> {
        pub items: Vec<T>,
        pub per_page: u64,
        pub next_cursor: Option<String>,
        pub prev_cursor: Option<String>,
    }

    impl<T> CursorPage<T> {
        /// An empty first page.
        pub fn empty(per_page: u64) -> Self {
            Self {
                items: Vec::new(),
                per_page,
                next_cursor: None,
                prev_cursor: None,
            }
        }

        /// The page shape `{data, meta}` with `data` in place of the rows. A keyset page has no
        /// total and no item numbers.
        pub fn into_page<U>(self, data: Vec<U>) -> Page<U> {
            Page {
                data,
                meta: PageMeta {
                    per_page: self.per_page,
                    total: None,
                    next_cursor: self.next_cursor,
                    prev_cursor: self.prev_cursor,
                    from: None,
                    to: None,
                },
            }
        }
    }

    struct Cursor {
        values: Vec<CursorValue>,
        points_to_next: bool,
    }

    impl Keyset {
        pub fn new(orders: impl Into<Vec<Order>>) -> Self {
            Self { orders: orders.into() }
        }

        /// Reads one page of `query` after or before `cursor`. `values` gives the value of each
        /// ordered column of a row, in the order of the keyset.
        pub async fn paginate<T: FromRow + Send + 'static>(
            &self,
            query: Builder,
            per_page: u64,
            cursor: Option<&str>,
            values: impl Fn(&T) -> Vec<CursorValue>,
        ) -> laravel::Result<Result<CursorPage<T>, BadCursor>> {
            self.paginate_all(vec![query], per_page, cursor, values).await
        }

        /// One page of the rows of all the `queries`, in one statement. No row can be in two of the
        /// queries. Each query gets the cursor, the order and the limit, so the database reads at
        /// most one page of each query from its index.
        pub async fn paginate_all<T: FromRow + Send + 'static>(
            &self,
            queries: Vec<Builder>,
            per_page: u64,
            cursor: Option<&str>,
            values: impl Fn(&T) -> Vec<CursorValue>,
        ) -> laravel::Result<Result<CursorPage<T>, BadCursor>> {
            let cursor = match cursor.filter(|cursor| !cursor.is_empty()) {
                None => None,
                Some(text) => match self.decode(text) {
                    Some(cursor) => Some(cursor),
                    None => return Ok(Err(BadCursor)),
                },
            };
            let backwards = cursor.as_ref().is_some_and(|cursor| !cursor.points_to_next);
            let mut pages: Vec<Builder> = queries
                .into_iter()
                .map(|query| {
                    let query = query.when_some(cursor.as_ref(), |query, cursor| {
                        query.filter(self.after(&cursor.values, backwards))
                    });

                    self.ordered(query, backwards, |order| order.column).limit(per_page + 1)
                })
                .collect();
            let query = match pages.len() {
                0 => return Ok(Ok(CursorPage::empty(per_page))),
                1 => pages.remove(0),
                // The union has no table name, so its order has the names of the row.
                _ => self
                    .ordered(db::union_all(pages), backwards, |order| order.key)
                    .limit(per_page + 1),
            };
            let mut items: Vec<T> = query.get().await?;
            let has_more = items.len() as u64 > per_page;
            items.truncate(per_page as usize);

            if backwards {
                items.reverse();
            }

            let (has_next, has_previous) = match &cursor {
                None => (has_more, false),
                Some(cursor) if cursor.points_to_next => (has_more, true),
                Some(_) => (true, has_more),
            };
            let edge =
                |item: Option<&T>, points_to_next: bool| item.map(|item| self.encode(&values(item), points_to_next));

            Ok(Ok(CursorPage {
                next_cursor: if has_next { edge(items.last(), true) } else { None },
                prev_cursor: if has_previous { edge(items.first(), false) } else { None },
                items,
                per_page,
            }))
        }

        /// The query in the order of the list, or in the opposite order when `backwards`.
        fn ordered(&self, query: Builder, backwards: bool, name: impl Fn(&Order) -> &'static str) -> Builder {
            self.orders.iter().fold(query, |query, order| {
                let column = col(name(order));

                query.order_by(if order.descending == backwards {
                    column.asc()
                } else {
                    column.desc()
                })
            })
        }

        /// The rows after the cursor row in the order of the list, or before it when `backwards`:
        /// `a <= x AND ((a < x) OR (a = x AND b < y) ...)` for a descending order. `a <= x` does not
        /// change the rows. It lets the database start at the cursor in an index on `a`, and not
        /// read each row before it.
        fn after(&self, values: &[CursorValue], backwards: bool) -> db::Condition {
            let mut any: Option<db::Condition> = None;

            for (index, order) in self.orders.iter().enumerate() {
                let operator = if order.descending == backwards {
                    Operator::Greater
                } else {
                    Operator::Less
                };
                let mut all = values[index].condition(order.column, operator);

                for (earlier, value) in self.orders[..index].iter().zip(values) {
                    all = value.condition(earlier.column, Operator::Equal) & all;
                }

                any = Some(match any {
                    None => all,
                    Some(any) => any | all,
                });
            }

            let first = &self.orders[0];
            let operator = if first.descending == backwards {
                Operator::GreaterOrEqual
            } else {
                Operator::LessOrEqual
            };

            values[0].condition(first.column, operator) & any.expect("a keyset has at least one column")
        }

        fn encode(&self, values: &[CursorValue], points_to_next: bool) -> String {
            let mut object = Map::new();

            for (order, value) in self.orders.iter().zip(values) {
                object.insert(order.key.to_owned(), value.to_json());
            }
            object.insert("_pointsToNextItems".to_owned(), Value::Bool(points_to_next));

            let encoded = URL_SAFE_NO_PAD.encode(Value::Object(object).to_string());
            let signature = signature(&encoded);

            format!("{encoded}.{signature}")
        }

        fn decode(&self, text: &str) -> Option<Cursor> {
            let (encoded, given) = text.split_once('.')?;

            if !crypto::constant_time_eq(signature(encoded).as_bytes(), given.as_bytes()) {
                return None;
            }

            let json = URL_SAFE_NO_PAD.decode(encoded.trim_end_matches('=')).ok()?;
            let Value::Object(object) = serde_json::from_slice::<Value>(&json).ok()? else {
                return None;
            };
            let points_to_next = object.get("_pointsToNextItems")?.as_bool()?;
            let values = self
                .orders
                .iter()
                .map(|order| {
                    let value = object.get(order.key)?;

                    match order.kind {
                        Kind::Integer => value.as_i64().map(CursorValue::Integer),
                        Kind::Time => civil::DateTime::strptime(TIME_FORMAT, value.as_str()?)
                            .ok()
                            .map(CursorValue::Time),
                        Kind::Text => value.as_str().map(|text| CursorValue::Text(text.to_owned())),
                    }
                })
                .collect::<Option<Vec<_>>>()?;

            Some(Cursor { values, points_to_next })
        }
    }

    /// The first 32 hex characters of the HMAC of the cursor.
    fn signature(encoded: &str) -> String {
        let mut signature = crypto::hmac_sha256_hex(
            crypto::app_key().as_bytes(),
            format!("page-cursor|{encoded}").as_bytes(),
        );
        signature.truncate(32);

        signature
    }
}
