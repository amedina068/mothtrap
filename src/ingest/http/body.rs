//! The request body: the size limits, the `Content-Encoding`, and the
//! content types.
//!
//! - `Content-Encoding`: none, `identity`, `gzip`, `deflate`, `br`, `zstd`.
//!   A list such as `gzip, br` is decoded from the last to the first. A list
//!   has at most `MAX_CODINGS` codings. The handlers check the list from the
//!   headers before they read the body (`check_encoding`).
//! - Content types: the body itself for `application/x-sentry-envelope`,
//!   `application/json`, `text/plain` and every other type. For
//!   `multipart/form-data` and `application/x-www-form-urlencoded`, the
//!   payload is a named field. The browser SDKs use these types to avoid a
//!   CORS preflight, and then they send the payload as the full body. So
//!   when the body starts with `{`, the body is the payload.
//! - The handlers read the body before they answer, also for an early
//!   answer (`drain`). They decode the body only after the key check, and
//!   on the blocking threads (`AppState::decode`).
//! - Each read has a time limit (`Settings::body_timeout`). Before the key
//!   check, the bytes that a handler holds come from one shared budget
//!   (`Settings::unverified_body_bytes`). With no free bytes, the answer is
//!   429.

use std::borrow::Cow;
use std::io::{self, BufRead, BufReader, Read};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::HeaderMap;
use axum::http::header::{CONTENT_ENCODING, CONTENT_TYPE};
use bytes::Bytes;
use flate2::read::{DeflateDecoder, MultiGzDecoder, ZlibDecoder};
use futures_util::StreamExt;
use ingest_core::limits::http::{MAX_BODY_BYTES, MAX_CODINGS};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum BodyError {
    #[error("the request body is larger than the limit")]
    TooLarge,
    #[error("the content encoding \"{0}\" is not supported")]
    UnsupportedEncoding(String),
    #[error("the request has more than {MAX_CODINGS} content encodings")]
    TooManyCodings,
    #[error("the request body cannot be decoded: {0}")]
    Decode(String),
    #[error("the request body cannot be read")]
    Read,
    #[error("the envelope header is longer than {0} bytes")]
    LongHeader(usize),
    #[error("the request body did not arrive in time")]
    Timeout,
    #[error("the server holds too many request bodies with no checked key")]
    Busy,
}

/// Reads the body with a limit on the bytes before decompression. When the
/// body is larger than `limit`, it reads and discards the rest (`drain`),
/// and then returns `TooLarge`. The whole read must end in `timeout`.
pub async fn read(body: Body, limit: usize, timeout: Duration) -> Result<Bytes, BodyError> {
    let mut stream = body.into_data_stream();
    within(timeout, async move {
        let mut chunks = Chunks::default();
        chunks.collect(&mut stream, limit + 1, None).await?;
        chunks.finish(&mut stream, limit).await
    })
    .await
}

/// Reads a body before the key check. Each chunk takes its bytes from
/// `budget`, the bytes that all the requests with no checked key can hold
/// together. The `Hold` keeps the bytes until the caller drops it, after
/// the key check. With no free bytes in `budget`, the result is `Busy`.
pub async fn read_unverified(
    body: Body,
    limit: usize,
    timeout: Duration,
    budget: &Arc<Semaphore>,
) -> Result<(Bytes, Hold), BodyError> {
    let mut stream = body.into_data_stream();
    within(timeout, async move {
        let mut chunks = Chunks::default();
        let mut hold = Hold::default();
        if let Err(problem) = chunks.collect(&mut stream, limit + 1, Some((budget, &mut hold))).await {
            drop(hold);
            return Err(chunks.fail(&mut stream, limit, problem).await);
        }
        Ok((chunks.finish(&mut stream, limit).await?, hold))
    })
    .await
}

/// Reads the first `size` bytes of a body before the key check, or the
/// whole body when it is shorter. The bytes come from `budget`, as in
/// `read_unverified`. After the key check, `Prefix::read_rest` reads the
/// rest of the body, and `Prefix::discard` discards it.
pub async fn read_prefix(
    body: Body,
    size: usize,
    limit: usize,
    timeout: Duration,
    budget: &Arc<Semaphore>,
) -> Result<Prefix, BodyError> {
    let mut stream = body.into_data_stream();
    within(timeout, async move {
        let mut chunks = Chunks::default();
        let mut hold = Hold::default();
        let ended = match chunks
            .collect(&mut stream, size.min(limit + 1), Some((budget, &mut hold)))
            .await
        {
            Ok(ended) => ended,
            Err(problem) => {
                drop(hold);
                return Err(chunks.fail(&mut stream, limit, problem).await);
            }
        };
        if chunks.total > limit {
            drop(hold);
            return Err(chunks.fail(&mut stream, limit, BodyError::TooLarge).await);
        }
        let total = chunks.total;
        Ok(Prefix {
            head: chunks.concat(),
            rest: (!ended).then_some(stream),
            total,
            hold,
        })
    })
    .await
}

/// The first bytes of a body, read before the key check.
pub struct Prefix {
    head: Bytes,
    rest: Option<axum::body::BodyDataStream>,
    total: usize,
    hold: Hold,
}

impl Prefix {
    /// The bytes that `read_prefix` read.
    pub fn head(&self) -> &Bytes {
        &self.head
    }

    /// Reads the rest of the body after the key check passed. The bytes of
    /// the prefix go back to the budget first.
    pub async fn read_rest(self, limit: usize, timeout: Duration) -> Result<Bytes, BodyError> {
        let Prefix {
            head,
            rest,
            total,
            hold,
        } = self;
        drop(hold);
        let mut chunks = Chunks {
            chunks: vec![head],
            total,
        };
        let Some(mut stream) = rest else {
            return chunks.finish_ended(limit);
        };
        within(timeout, async move {
            chunks.collect(&mut stream, limit + 1, None).await?;
            chunks.finish(&mut stream, limit).await
        })
        .await
    }

    /// Discards the prefix and the rest of the body. It returns the size of
    /// the body, at most a bit more than `MAX_BODY_BYTES`.
    pub async fn discard(self, timeout: Duration) -> usize {
        let Prefix { rest, total, .. } = self;
        match rest {
            Some(mut stream) => discard_within(&mut stream, total, timeout).await,
            None => total,
        }
    }
}

/// A hold on bytes of the budget of the requests with no checked key.
/// Dropping it gives the bytes back.
#[derive(Default)]
pub struct Hold(Option<OwnedSemaphorePermit>);

impl Hold {
    fn take(&mut self, budget: &Arc<Semaphore>, bytes: usize) -> Result<(), BodyError> {
        if bytes == 0 {
            return Ok(());
        }
        let count = u32::try_from(bytes).map_err(|_| BodyError::Busy)?;
        let permit = Arc::clone(budget)
            .try_acquire_many_owned(count)
            .map_err(|_| BodyError::Busy)?;
        match &mut self.0 {
            Some(held) => held.merge(permit),
            None => self.0 = Some(permit),
        }
        Ok(())
    }
}

/// The chunks of a body that the ingest read.
#[derive(Default)]
struct Chunks {
    chunks: Vec<Bytes>,
    total: usize,
}

impl Chunks {
    /// Reads chunks until the body ends or until `stop` bytes are read.
    /// Returns true when the body ended.
    async fn collect(
        &mut self,
        stream: &mut axum::body::BodyDataStream,
        stop: usize,
        mut budget: Option<(&Arc<Semaphore>, &mut Hold)>,
    ) -> Result<bool, BodyError> {
        while self.total < stop {
            let Some(chunk) = stream.next().await else {
                return Ok(true);
            };
            let chunk = chunk.map_err(|_| BodyError::Read)?;
            self.total += chunk.len();
            if let Some((budget, hold)) = &mut budget {
                hold.take(budget, chunk.len())?;
            }
            self.chunks.push(chunk);
        }
        Ok(false)
    }

    /// The body after `collect`: `TooLarge` after a discard of the rest
    /// when it is over `limit`, else the bytes.
    async fn finish(self, stream: &mut axum::body::BodyDataStream, limit: usize) -> Result<Bytes, BodyError> {
        if self.total > limit {
            return Err(self.fail(stream, limit, BodyError::TooLarge).await);
        }
        Ok(self.concat())
    }

    fn finish_ended(self, limit: usize) -> Result<Bytes, BodyError> {
        if self.total > limit {
            return Err(BodyError::TooLarge);
        }
        Ok(self.concat())
    }

    /// Drops the chunks and discards the rest of the body. A body over
    /// `limit` gives `TooLarge`, else the error stays.
    async fn fail(self, stream: &mut axum::body::BodyDataStream, limit: usize, problem: BodyError) -> BodyError {
        let Chunks { chunks, total } = self;
        drop(chunks);
        if problem == BodyError::Read {
            return problem;
        }
        if discard(stream, total).await > limit {
            BodyError::TooLarge
        } else {
            problem
        }
    }

    fn concat(self) -> Bytes {
        // One chunk needs no copy.
        match <[Bytes; 1]>::try_from(self.chunks) {
            Ok([chunk]) => chunk,
            Err(chunks) => Bytes::from(chunks.concat()),
        }
    }
}

/// Runs a body read with a time limit. A body that does not arrive in time
/// gives `Timeout`, and the bytes that it held go back.
async fn within<T>(timeout: Duration, read: impl Future<Output = Result<T, BodyError>>) -> Result<T, BodyError> {
    tokio::time::timeout(timeout, read)
        .await
        .unwrap_or(Err(BodyError::Timeout))
}

/// Reads the body to the end and keeps nothing. It returns the number of
/// bytes. NGINX streams the body to the ingest, and it answers 502 when the
/// ingest answers before it reads the body. So each early answer drains the
/// body first. It stops after `MAX_BODY_BYTES`, the limit of NGINX, or
/// after `timeout`.
pub async fn drain(body: Body, timeout: Duration) -> usize {
    discard_within(&mut body.into_data_stream(), 0, timeout).await
}

async fn discard_within(stream: &mut axum::body::BodyDataStream, start: usize, timeout: Duration) -> usize {
    let mut total = start;
    let _ = tokio::time::timeout(timeout, async {
        while total <= MAX_BODY_BYTES {
            match stream.next().await {
                Some(Ok(chunk)) => total += chunk.len(),
                _ => break,
            }
        }
    })
    .await;
    total
}

async fn discard(stream: &mut axum::body::BodyDataStream, mut total: usize) -> usize {
    while total <= MAX_BODY_BYTES {
        match stream.next().await {
            Some(Ok(chunk)) => total += chunk.len(),
            _ => break,
        }
    }
    total
}

/// A content coding that the ingest decodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Coding {
    Gzip,
    Deflate,
    Brotli,
    Zstd,
}

impl Coding {
    /// The coding of one name of `Content-Encoding`. `None` for `identity`
    /// and for an empty name.
    fn parse(name: &str) -> Result<Option<Self>, BodyError> {
        let name = name.trim();
        let coding = if name.is_empty() || name.eq_ignore_ascii_case("identity") {
            None
        } else if name.eq_ignore_ascii_case("gzip") || name.eq_ignore_ascii_case("x-gzip") {
            Some(Self::Gzip)
        } else if name.eq_ignore_ascii_case("deflate") {
            Some(Self::Deflate)
        } else if name.eq_ignore_ascii_case("br") {
            Some(Self::Brotli)
        } else if name.eq_ignore_ascii_case("zstd") {
            Some(Self::Zstd)
        } else {
            return Err(BodyError::UnsupportedEncoding(name.to_ascii_lowercase()));
        };
        Ok(coding)
    }
}

/// The content codings of the request, from the last to the first. An
/// empty list means no decompression. One pass over the header refuses an
/// unknown coding and a list with more than `MAX_CODINGS` codings, so a
/// long header costs no memory.
fn codings(headers: &HeaderMap) -> Result<Vec<Coding>, BodyError> {
    let Some(value) = headers.get(CONTENT_ENCODING).and_then(|value| value.to_str().ok()) else {
        return Ok(Vec::new());
    };
    let mut codings = Vec::with_capacity(MAX_CODINGS);
    for name in value.split(',') {
        let Some(coding) = Coding::parse(name)? else {
            continue;
        };
        if codings.len() == MAX_CODINGS {
            return Err(BodyError::TooManyCodings);
        }
        codings.push(coding);
    }
    codings.reverse();
    Ok(codings)
}

/// Checks the `Content-Encoding` of the request from the headers only. The
/// handlers call it before they read the body.
pub fn check_encoding(headers: &HeaderMap) -> Result<(), BodyError> {
    codings(headers).map(drop)
}

/// True when the two bytes are a zlib header (RFC 1950).
fn is_zlib(head: &[u8]) -> bool {
    match head {
        [cmf, flg, ..] => cmf & 0x0f == 8 && cmf >> 4 <= 7 && (u16::from(*cmf) << 8 | u16::from(*flg)) % 31 == 0,
        _ => false,
    }
}

#[expect(clippy::needless_pass_by_value, reason = "`map_err` gives the error by value")]
fn decode_error(error: impl ToString) -> BodyError {
    BodyError::Decode(error.to_string())
}

/// A reader that decompresses the body as a stream. It decodes only the
/// bytes that the caller reads.
fn decoder<'a>(codings: &[Coding], body: &'a [u8]) -> Result<Box<dyn Read + 'a>, BodyError> {
    let mut reader: Box<dyn Read + 'a> = Box::new(body);
    for coding in codings {
        reader = match coding {
            Coding::Gzip => Box::new(MultiGzDecoder::new(reader)),
            Coding::Deflate => {
                // Some clients send raw deflate with no zlib header.
                let mut buffered = BufReader::new(reader);
                if is_zlib(buffered.fill_buf().map_err(decode_error)?) {
                    Box::new(ZlibDecoder::new(buffered))
                } else {
                    Box::new(DeflateDecoder::new(buffered))
                }
            }
            Coding::Brotli => Box::new(brotli_decompressor::Decompressor::new(reader, 4096)),
            Coding::Zstd => Box::new(ruzstd::decoding::StreamingDecoder::new(reader).map_err(decode_error)?),
        };
    }
    Ok(reader)
}

/// Decodes the `Content-Encoding` of the request. The result is at most
/// `limit` bytes. `decoded` gets the bytes that the decompression made.
pub fn decode(headers: &HeaderMap, body: Bytes, limit: usize, decoded: &mut u64) -> Result<Bytes, BodyError> {
    let codings = codings(headers)?;
    if codings.is_empty() {
        return check_size(body, limit);
    }
    let mut output = Vec::new();
    let result = decoder(&codings, &body)?
        .take(limit as u64 + 1)
        .read_to_end(&mut output);
    *decoded += output.len() as u64;
    result.map_err(decode_error)?;
    check_size(Bytes::from(output), limit)
}

/// Decodes only the first line of the body: the envelope header. It reads
/// at most `limit` bytes. The line has no newline. `decoded` gets the bytes
/// that the decompression made.
pub fn first_line(headers: &HeaderMap, body: &[u8], limit: usize, decoded: &mut u64) -> Result<Vec<u8>, BodyError> {
    let codings = codings(headers)?;
    let mut reader = decoder(&codings, body)?;
    let mut line = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let room = (limit + 1 - line.len()).min(chunk.len());
        let count = match reader.read(&mut chunk[..room]) {
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(decode_error(error)),
        };
        if !codings.is_empty() {
            *decoded += count as u64;
        }
        if count == 0 {
            break;
        }
        if let Some(newline) = chunk[..count].iter().position(|b| *b == b'\n') {
            line.extend_from_slice(&chunk[..newline]);
            break;
        }
        line.extend_from_slice(&chunk[..count]);
        if line.len() > limit {
            return Err(BodyError::LongHeader(limit));
        }
    }
    if line.len() > limit {
        return Err(BodyError::LongHeader(limit));
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Ok(line)
}

fn check_size(data: Bytes, limit: usize) -> Result<Bytes, BodyError> {
    if data.len() > limit {
        Err(BodyError::TooLarge)
    } else {
        Ok(data)
    }
}

/// The media type of the request, in lowercase, with no parameters.
pub fn media_type(headers: &HeaderMap) -> String {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_default()
}

fn starts_with_json(body: &[u8]) -> bool {
    body.iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|byte| *byte == b'{')
}

/// Returns the payload of the request. A body that starts with `{` is the
/// payload. Else, for a form, `fields` are the field names that can hold
/// the payload, in order of rank. The first field of the best rank is the
/// payload. With no such field:
///
/// - `application/x-www-form-urlencoded`: the first field is the payload
///   when its value is not empty. Else the body is the payload.
/// - `multipart/form-data`: the first field with another name, or with no
///   name, is the payload, also when it is empty. A form with no field is
///   an error.
pub async fn payload(headers: &HeaderMap, body: Bytes, fields: &[&str]) -> Result<Bytes, BodyError> {
    let media = media_type(headers);
    if starts_with_json(&body) {
        return Ok(body);
    }
    match media.as_str() {
        "application/x-www-form-urlencoded" => Ok(form_field(&body, fields).map_or(body, Bytes::from)),
        "multipart/form-data" => {
            let content_type = headers
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default();
            let boundary =
                multer::parse_boundary(content_type).map_err(|error| BodyError::Decode(error.to_string()))?;
            let stream = futures_util::stream::once(async move { Ok::<_, io::Error>(body) });
            let mut multipart = multer::Multipart::new(stream, boundary);
            let mut first = None;
            let mut best: Option<(usize, Bytes)> = None;
            while let Some(field) = multipart
                .next_field()
                .await
                .map_err(|error| BodyError::Decode(error.to_string()))?
            {
                let rank = field.name().and_then(|name| fields.iter().position(|f| *f == name));
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|error| BodyError::Decode(error.to_string()))?;
                match rank {
                    Some(rank) if best.as_ref().is_none_or(|(best, _)| rank < *best) => best = Some((rank, bytes)),
                    Some(_) => {}
                    None if first.is_none() => first = Some(bytes),
                    None => {}
                }
            }
            best.map(|(_, bytes)| bytes)
                .or(first)
                .ok_or_else(|| BodyError::Decode("the form has no field".into()))
        }
        _ => Ok(body),
    }
}

/// The payload field of an `application/x-www-form-urlencoded` body, or
/// `None` when the body itself is the payload. It reads the pairs one at a
/// time and keeps at most two values, so a body with millions of pairs
/// costs no memory. Only the value that it returns is copied.
fn form_field(body: &[u8], fields: &[&str]) -> Option<String> {
    let mut best: Option<(usize, Cow<'_, str>)> = None;
    // The first pair. It counts only when no pair has a payload name, so
    // the first pair with another name is the same.
    let mut first: Option<Cow<'_, str>> = None;
    for (key, value) in form_urlencoded::parse(body) {
        match fields.iter().position(|field| *field == key) {
            Some(rank) if best.as_ref().is_none_or(|(best, _)| rank < *best) => {
                best = Some((rank, value));
                if rank == 0 {
                    break;
                }
            }
            Some(_) => {}
            None if first.is_none() => first = Some(value),
            None => {}
        }
    }
    // A body that is not a form parses as one field with no value. Then
    // the body itself is the payload.
    best.map(|(_, value)| value)
        .or_else(|| first.filter(|value| !value.is_empty()))
        .map(Cow::into_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use std::io::Write;

    fn decode(headers: &HeaderMap, body: Bytes, limit: usize) -> Result<Bytes, BodyError> {
        super::decode(headers, body, limit, &mut 0)
    }

    fn headers(encoding: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_ENCODING, HeaderValue::from_str(encoding).unwrap());
        headers
    }

    #[test]
    fn gzip_and_deflate() {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(b"hello").unwrap();
        let gzip = gzip.finish().unwrap();
        assert_eq!(decode(&headers("gzip"), gzip.into(), 100).unwrap(), "hello");

        let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        zlib.write_all(b"hello").unwrap();
        assert_eq!(
            decode(&headers("deflate"), zlib.finish().unwrap().into(), 100).unwrap(),
            "hello"
        );

        let mut raw = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        raw.write_all(b"hello").unwrap();
        assert_eq!(
            decode(&headers("deflate"), raw.finish().unwrap().into(), 100).unwrap(),
            "hello"
        );
    }

    #[test]
    fn a_decoded_body_over_the_limit_is_too_large() {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        gzip.write_all(&vec![b'a'; 10_000]).unwrap();
        let gzip = gzip.finish().unwrap();
        assert!(gzip.len() < 100);
        assert_eq!(decode(&headers("gzip"), gzip.into(), 1000), Err(BodyError::TooLarge));
    }

    #[test]
    fn two_codings_decode_from_the_last_to_the_first() {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(b"hello").unwrap();
        let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        zlib.write_all(&gzip.finish().unwrap()).unwrap();
        let mut decoded = 0;
        assert_eq!(
            super::decode(
                &headers("gzip, deflate"),
                zlib.finish().unwrap().into(),
                100,
                &mut decoded
            )
            .unwrap(),
            "hello"
        );
        assert!(decoded > 0);
    }

    #[test]
    fn the_first_line_decodes_only_the_envelope_header() {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(b"{\"dsn\":\"x\"}\r\n").unwrap();
        gzip.write_all(&vec![b'{'; 1_000_000]).unwrap();
        let body = gzip.finish().unwrap();
        let mut decoded = 0;
        assert_eq!(
            first_line(&headers("gzip"), &body, 1024, &mut decoded).unwrap(),
            b"{\"dsn\":\"x\"}"
        );
        assert!(decoded <= 4096, "{decoded}");

        // A header with no newline is the whole body.
        assert_eq!(first_line(&HeaderMap::new(), b"{}", 1024, &mut 0).unwrap(), b"{}");
        assert_eq!(
            first_line(&HeaderMap::new(), &[b'x'; 2000], 1024, &mut 0),
            Err(BodyError::LongHeader(1024))
        );
    }

    #[tokio::test]
    async fn read_drains_a_body_over_the_limit() {
        let chunks = (0..4).map(|_| Ok::<_, io::Error>(Bytes::from(vec![b' '; 1000])));
        let body = Body::from_stream(futures_util::stream::iter(chunks));
        assert_eq!(read(body, 1500, SECOND).await, Err(BodyError::TooLarge));

        let chunks = (0..4).map(|_| Ok::<_, io::Error>(Bytes::from(vec![b' '; 1000])));
        let body = Body::from_stream(futures_util::stream::iter(chunks));
        assert_eq!(drain(body, SECOND).await, 4000);
        assert_eq!(read(Body::from("abc"), 3, SECOND).await.unwrap(), "abc");
    }

    const SECOND: Duration = Duration::from_secs(1);

    /// A body that sends `chunks` and then never ends.
    fn stalled(chunks: Vec<Vec<u8>>) -> Body {
        let chunks = futures_util::stream::iter(chunks.into_iter().map(|chunk| Ok::<_, io::Error>(Bytes::from(chunk))));
        Body::from_stream(chunks.chain(futures_util::stream::pending()))
    }

    #[tokio::test]
    async fn a_slow_body_stops_at_the_timeout_and_gives_its_bytes_back() {
        let budget = Arc::new(Semaphore::new(10_000));
        let short = Duration::from_millis(50);

        assert_eq!(
            read(stalled(vec![vec![b'x'; 100]]), 1000, short).await,
            Err(BodyError::Timeout)
        );
        assert_eq!(
            read_unverified(stalled(vec![vec![b'x'; 100]]), 1000, short, &budget)
                .await
                .err(),
            Some(BodyError::Timeout)
        );
        assert_eq!(budget.available_permits(), 10_000);
        assert_eq!(
            read_prefix(stalled(vec![vec![b'x'; 100]]), 500, 1000, short, &budget)
                .await
                .err(),
            Some(BodyError::Timeout)
        );
        assert_eq!(budget.available_permits(), 10_000);
        let started = std::time::Instant::now();
        assert_eq!(drain(stalled(vec![vec![b'x'; 100]]), short).await, 100);
        assert!(started.elapsed() < SECOND);
    }

    #[tokio::test]
    async fn the_bytes_before_the_key_check_come_from_the_budget() {
        let budget = Arc::new(Semaphore::new(1000));
        let (bytes, hold) = read_unverified(Body::from(vec![b'a'; 600]), 1000, SECOND, &budget)
            .await
            .unwrap();
        assert_eq!(bytes.len(), 600);
        assert_eq!(budget.available_permits(), 400);

        // A second body over the free bytes gets Busy and holds nothing.
        assert_eq!(
            read_unverified(Body::from(vec![b'b'; 500]), 1000, SECOND, &budget)
                .await
                .err(),
            Some(BodyError::Busy)
        );
        assert_eq!(budget.available_permits(), 400);
        drop(hold);
        assert_eq!(budget.available_permits(), 1000);
    }

    #[tokio::test]
    async fn a_prefix_holds_only_its_first_bytes() {
        let budget = Arc::new(Semaphore::new(1000));
        let chunks: Vec<Vec<u8>> = (0..10).map(|_| vec![b'c'; 300]).collect();
        let body = Body::from_stream(futures_util::stream::iter(
            chunks.into_iter().map(|chunk| Ok::<_, io::Error>(Bytes::from(chunk))),
        ));
        let prefix = read_prefix(body, 500, 5000, SECOND, &budget).await.unwrap();
        assert_eq!(prefix.head().len(), 600);
        assert_eq!(budget.available_permits(), 400);
        let all = prefix.read_rest(5000, SECOND).await.unwrap();
        assert_eq!(all.len(), 3000);
        assert_eq!(budget.available_permits(), 1000);

        // Over the limit: TooLarge, after the prefix or after the rest.
        let body = Body::from(vec![b'd'; 3000]);
        assert_eq!(
            read_prefix(body, 500, 2000, SECOND, &budget).await.err(),
            Some(BodyError::TooLarge)
        );
        let chunks: Vec<Vec<u8>> = (0..10).map(|_| vec![b'c'; 300]).collect();
        let body = Body::from_stream(futures_util::stream::iter(
            chunks.into_iter().map(|chunk| Ok::<_, io::Error>(Bytes::from(chunk))),
        ));
        let prefix = read_prefix(body, 500, 2000, SECOND, &budget).await.unwrap();
        assert_eq!(prefix.discard(SECOND).await, 3000);
        assert_eq!(budget.available_permits(), 1000);
    }

    #[test]
    fn an_unknown_encoding_is_an_error() {
        assert_eq!(
            decode(&headers("lzma"), Bytes::from_static(b"x"), 100),
            Err(BodyError::UnsupportedEncoding("lzma".into()))
        );
    }

    #[test]
    fn the_codings_come_from_the_headers_with_a_limit() {
        assert_eq!(codings(&HeaderMap::new()), Ok(vec![]));
        assert_eq!(
            codings(&headers("gzip, Deflate")),
            Ok(vec![Coding::Deflate, Coding::Gzip])
        );
        assert_eq!(
            codings(&headers("identity, x-gzip, , identity, br")),
            Ok(vec![Coding::Brotli, Coding::Gzip])
        );
        assert_eq!(codings(&headers("gzip, gzip, gzip")), Err(BodyError::TooManyCodings));
        assert_eq!(
            codings(&headers("gzip, LZMA")),
            Err(BodyError::UnsupportedEncoding("lzma".into()))
        );
        assert_eq!(check_encoding(&headers("zstd")), Ok(()));
        assert_eq!(
            decode(&headers("gzip, gzip, gzip"), Bytes::from_static(b"x"), 100),
            Err(BodyError::TooManyCodings)
        );
        assert_eq!(
            first_line(&headers("br, br, br"), b"x", 100, &mut 0),
            Err(BodyError::TooManyCodings)
        );

        // The header of the review: 50,000 codings. The check stops at the
        // third coding.
        let long = vec!["gzip"; 50_000].join(",");
        let started = std::time::Instant::now();
        assert_eq!(check_encoding(&headers(&long)), Err(BodyError::TooManyCodings));
        assert!(started.elapsed() < SECOND);
    }

    /// The form rule before the lazy parse: it kept every pair.
    fn form_field_with_all_pairs(body: &[u8], fields: &[&str]) -> Option<String> {
        let pairs: Vec<(String, String)> = form_urlencoded::parse(body)
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        fields
            .iter()
            .find_map(|field| pairs.iter().find(|(key, _)| key == field))
            .or_else(|| pairs.first().filter(|(_, value)| !value.is_empty()))
            .map(|(_, value)| value.clone())
    }

    #[test]
    fn the_lazy_form_parse_gives_the_same_field() {
        let fields = ["envelope", "sentry"];
        let bodies: [&[u8]; 16] = [
            b"",
            b"&&",
            b"a",
            b"a=",
            b"a=1",
            b"a=&b=2",
            b"a=1&sentry=2",
            b"sentry=2&envelope=1",
            b"sentry=2&envelope=1&envelope=3",
            b"sentry=&envelope=",
            b"a=1&sentry=2&sentry=3",
            b"%65nvelope=%7B%7D&sentry=x",
            b"x=%7B%22a%22%3A1%7D&y=2",
            b"not json\nfoo",
            b"=v&sentry",
            b"a+b=c+d&sentry=%ZZ",
        ];
        for body in bodies {
            assert_eq!(
                form_field(body, &fields),
                form_field_with_all_pairs(body, &fields),
                "{}",
                String::from_utf8_lossy(body)
            );
        }
    }

    #[tokio::test]
    async fn a_form_with_a_million_pairs_keeps_no_pair() {
        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        // 2 MiB of `a&`: one million pairs with no value. The parse keeps
        // no pair, and the body is the payload. (The tests run with no
        // optimization, so a larger body is slow here. The pull request has
        // the memory of a 20 MiB body in the release image.)
        let mut body = b"a&".repeat(1024 * 1024);
        let started = std::time::Instant::now();
        let answer = payload(&headers, Bytes::from(body.clone()), &["payload"])
            .await
            .unwrap();
        assert_eq!(answer.len(), body.len());
        body.extend_from_slice(b"payload=%7B%7D");
        let answer = payload(&headers, Bytes::from(body), &["payload"]).await.unwrap();
        assert_eq!(answer, "{}");
        assert!(started.elapsed() < Duration::from_secs(30), "{:?}", started.elapsed());
    }

    #[tokio::test]
    async fn a_form_field_holds_the_payload() {
        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        let body = Bytes::from("payload=%7B%22a%22%3A1%7D");
        assert_eq!(payload(&headers, body, &["payload"]).await.unwrap(), "{\"a\":1}");

        // A body that is not a form is the payload.
        let body = Bytes::from("not json\nfoo");
        assert_eq!(payload(&headers, body, &["payload"]).await.unwrap(), "not json\nfoo");

        // A browser SDK sends JSON with a form content type.
        let body = Bytes::from("{\"a\":1}");
        assert_eq!(payload(&headers, body, &["payload"]).await.unwrap(), "{\"a\":1}");
    }

    #[tokio::test]
    async fn a_multipart_field_holds_the_payload() {
        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("multipart/form-data; boundary=XyZ"),
        );
        let body = Bytes::from(
            "--XyZ\r\nContent-Disposition: form-data; name=\"other\"\r\n\r\nno\r\n--XyZ\r\nContent-Disposition: form-data; name=\"payload\"\r\n\r\n{\"a\":1}\r\n--XyZ--\r\n",
        );
        assert_eq!(payload(&headers, body, &["payload"]).await.unwrap(), "{\"a\":1}");

        // The first field of the best rank wins. With no payload name, the
        // first other field wins, also when it is empty.
        let body = Bytes::from(
            "--XyZ\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n\r\n--XyZ\r\nContent-Disposition: form-data; name=\"sentry\"\r\n\r\nb\r\n--XyZ\r\nContent-Disposition: form-data; name=\"envelope\"\r\n\r\nc\r\n--XyZ\r\nContent-Disposition: form-data; name=\"envelope\"\r\n\r\nd\r\n--XyZ--\r\n",
        );
        assert_eq!(payload(&headers, body, &["envelope", "sentry"]).await.unwrap(), "c");
        let body = Bytes::from(
            "--XyZ\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n\r\n--XyZ\r\nContent-Disposition: form-data; name=\"y\"\r\n\r\nb\r\n--XyZ--\r\n",
        );
        assert_eq!(payload(&headers, body, &["envelope"]).await.unwrap(), "");
    }
}
