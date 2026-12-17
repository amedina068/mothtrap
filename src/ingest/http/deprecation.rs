//! The deprecation headers of the Sentry and Rollbar routes. v0.4.0 deprecates both protocols, and
//! v1.0.0 removes them.
//!
//! Each answer of `/api/{project_id}/envelope/`, `/api/{project_id}/store/` and `/api/1/item/`
//! gets these headers, also a refusal, a 429 and the CORS preflight:
//!
//! - `Deprecation: @<unix time>` (RFC 9745), with the release time of v0.4.0.
//! - `Link: <APP_URL/docs/migrate>; rel="deprecation"`, the page with the migration guides.
//! - `Sunset: <HTTP date>` (RFC 8594), only when `RUSTYBAR_LEGACY_SUNSET` has a value.

use axum::http::HeaderValue;
use chrono::{DateTime, NaiveDate, Utc};
use laravel::config::Section;
use laravel::http::{Next, Request, Response, middleware};

use crate::ingest::config::IngestConfig;
use crate::services::app_url;

/// The release time of v0.4.0, in seconds since the Unix epoch. The `Deprecation` header gives it.
/// The value is the start of 2026-12-17 UTC. The release checklist in `CONTRIBUTING.md` sets the
/// real time.
pub const DEPRECATED_AT: i64 = 1_797_465_600;

/// The path of the page with the migration guides, on `APP_URL`.
pub const MIGRATE_PATH: &str = "/docs/migrate";

/// The variable with the removal date of the legacy routes.
pub const SUNSET_VARIABLE: &str = "RUSTYBAR_LEGACY_SUNSET";

/// Adds the deprecation headers to each answer of the legacy routes.
#[middleware]
pub async fn legacy_deprecation(config: Section<IngestConfig>, request: Request, next: Next) -> Response {
    let mut response = next.run(request).await.into_http();
    let headers = response.headers_mut();

    if let Ok(deprecation) = HeaderValue::from_str(&deprecation_value()) {
        headers.insert("deprecation", deprecation);
    }
    if let Ok(link) = HeaderValue::from_str(&link_value(&app_url::to(MIGRATE_PATH))) {
        headers.append("link", link);
    }
    if let Some(sunset) = config.legacy_sunset.as_deref().and_then(|text| parse_sunset(text).ok())
        && let Ok(value) = HeaderValue::from_str(&http_date(sunset))
    {
        headers.insert("sunset", value);
    }

    Response::from_http(response)
}

/// `@<unix time>`, the structured date of RFC 9745.
pub fn deprecation_value() -> String {
    format!("@{DEPRECATED_AT}")
}

/// The value of the `Link` header for the migration page.
pub fn link_value(url: &str) -> String {
    format!("<{url}>; rel=\"deprecation\"")
}

/// The time as an HTTP date (IMF-fixdate), for example `Thu, 01 Apr 2027 00:00:00 GMT`.
pub fn http_date(time: DateTime<Utc>) -> String {
    time.format("%a, %d %b %Y %H:%M:%S GMT").to_string()
}

/// Reads the removal date: an HTTP date, an RFC 3339 time, or an RFC 3339 date (the start of that
/// day in UTC).
pub fn parse_sunset(text: &str) -> Result<DateTime<Utc>, String> {
    let text = text.trim();

    if let Ok(time) = DateTime::parse_from_rfc3339(text) {
        return Ok(time.with_timezone(&Utc));
    }
    if let Ok(time) = DateTime::parse_from_rfc2822(text) {
        return Ok(time.with_timezone(&Utc));
    }
    if let Some(time) = NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
    {
        return Ok(time.and_utc());
    }

    Err(format!(
        "{SUNSET_VARIABLE} is \"{text}\". Use an HTTP date or an RFC 3339 date, for example 2027-04-01 or Thu, 01 Apr 2027 00:00:00 GMT."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deprecation_time_is_the_start_of_2026_12_17() {
        let time = DateTime::from_timestamp(DEPRECATED_AT, 0).unwrap();
        assert_eq!(time.to_rfc3339(), "2026-12-17T00:00:00+00:00");
        assert_eq!(deprecation_value(), "@1797465600");
    }

    #[test]
    fn the_sunset_reads_an_http_date_and_an_rfc_3339_date() {
        let expected = "Thu, 01 Apr 2027 00:00:00 GMT";
        for text in [
            "2027-04-01",
            " 2027-04-01 ",
            "2027-04-01T00:00:00Z",
            "2027-04-01T02:00:00+02:00",
            "Thu, 01 Apr 2027 00:00:00 GMT",
        ] {
            assert_eq!(http_date(parse_sunset(text).unwrap()), expected, "{text}");
        }
    }

    #[test]
    fn the_sunset_refuses_other_text() {
        for text in ["", "soon", "2027-13-01", "01/04/2027"] {
            let error = parse_sunset(text).unwrap_err();
            assert!(error.starts_with("RUSTYBAR_LEGACY_SUNSET is"), "{error}");
        }
    }

    #[test]
    fn the_link_names_the_relation() {
        assert_eq!(
            link_value("https://errors.example.com/docs/migrate"),
            "<https://errors.example.com/docs/migrate>; rel=\"deprecation\""
        );
    }
}
