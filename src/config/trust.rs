use laravel::config::Section;

/// The proxies and the hosts that the app trusts, as `Mothtrap.trusted_proxies` and
/// `Mothtrap.trusted_hosts` in the PHP app. Each variable is a comma-separated list.
#[derive(Debug, Clone, Section)]
pub struct Trust {
    /// More proxies after `127.0.0.1` and `::1`: IP addresses or networks, or `*` for all.
    #[env("TRUSTED_PROXIES")]
    pub trusted_proxies: Option<String>,
    /// More host names after the host of `APP_URL` and the loopback names.
    #[env("TRUSTED_HOSTS")]
    pub trusted_hosts: Option<String>,
}

impl Trust {
    /// The entries of `TRUSTED_PROXIES`, with no empty entry.
    pub fn proxies(&self) -> Vec<String> {
        list(self.trusted_proxies.as_deref())
    }

    /// The entries of `TRUSTED_HOSTS`, with no empty entry.
    pub fn hosts(&self) -> Vec<String> {
        list(self.trusted_hosts.as_deref())
    }
}

fn list(value: Option<&str>) -> Vec<String> {
    value
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_drops_the_spaces_and_the_empty_entries() {
        let trust = Trust {
            trusted_proxies: Some(" 10.0.0.0/8, ,172.17.0.1 ".to_owned()),
            trusted_hosts: None,
        };

        assert_eq!(trust.proxies(), ["10.0.0.0/8", "172.17.0.1"]);
        assert_eq!(trust.hosts(), [] as [String; 0]);
    }
}
