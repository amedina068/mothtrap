use laravel::prelude::*;

/// `bytes` random bytes from the operating system, as lowercase hex. The keys and the setup nonce
/// use the same format as the PHP app: `bin2hex(random_bytes(16))`.
pub fn hex(bytes: usize) -> laravel::Result<String> {
    let mut buffer = vec![0; bytes];

    getrandom::fill(&mut buffer).context("the system random source failed")?;

    Ok(::hex::encode(buffer))
}
