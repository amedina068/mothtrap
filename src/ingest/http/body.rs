//! The request body: the size limits, the `Content-Encoding`, and the
//! media type.
//!
//! - `Content-Encoding`: none, `identity`, `gzip`, `deflate`, `br`, `zstd`.
//!   A list such as `gzip, br` is decoded from the last to the first. A list
//!   has at most `MAX_CODINGS` codings. The handlers check the list from the
//!   headers before they read the body (`check_encoding`).
//! - The handlers read the body before they answer, also for an early
//!   answer (`drain`). They decode the body only after the key check, and
//!   on the blocking threads (`AppState::decode`).
//! - Each read has a time limit (`Settings::body_timeout`).

use std::io::{BufRead, BufReader, Read};
use std::time::Duration;

use axum::body::Body;
use axum::http::HeaderMap;
use axum::http::header::{CONTENT_ENCODING, CONTENT_TYPE};
use bytes::Bytes;
use flate2::read::{DeflateDecoder, MultiGzDecoder, ZlibDecoder};
use futures_util::StreamExt;
use ingest_core::limits::http::{MAX_BODY_BYTES, MAX_CODINGS};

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
    #[error("the request body did not arrive in time")]
    Timeout,
}

/// Reads the body with a limit on the bytes before decompression. When the
/// body is larger than `limit`, it reads and discards the rest (`drain`),
/// and then returns `TooLarge`. The whole read must end in `timeout`.
pub async fn read(body: Body, limit: usize, timeout: Duration) -> Result<Bytes, BodyError> {
    let mut stream = body.into_data_stream();
    within(timeout, async move {
        let mut chunks = Chunks::default();
        chunks.collect(&mut stream, limit + 1).await?;
        chunks.finish(&mut stream, limit).await
    })
    .await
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
    async fn collect(&mut self, stream: &mut axum::body::BodyDataStream, stop: usize) -> Result<bool, BodyError> {
        while self.total < stop {
            let Some(chunk) = stream.next().await else {
                return Ok(true);
            };
            let chunk = chunk.map_err(|_| BodyError::Read)?;
            self.total += chunk.len();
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
/// gives `Timeout`.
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
    let mut stream = body.into_data_stream();
    let mut total = 0;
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use std::io::{self, Write};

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
    async fn a_slow_body_stops_at_the_timeout() {
        let short = Duration::from_millis(50);

        assert_eq!(
            read(stalled(vec![vec![b'x'; 100]]), 1000, short).await,
            Err(BodyError::Timeout)
        );
        let started = std::time::Instant::now();
        assert_eq!(drain(stalled(vec![vec![b'x'; 100]]), short).await, 100);
        assert!(started.elapsed() < SECOND);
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

        // The header of the review: 50,000 codings. The check stops at the
        // third coding.
        let long = vec!["gzip"; 50_000].join(",");
        let started = std::time::Instant::now();
        assert_eq!(check_encoding(&headers(&long)), Err(BodyError::TooManyCodings));
        assert!(started.elapsed() < SECOND);
    }
}
