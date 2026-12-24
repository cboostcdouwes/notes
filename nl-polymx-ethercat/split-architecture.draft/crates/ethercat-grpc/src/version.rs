//! The interface's version, kept beside the protocol and apart from any package's version.

use semver::Version;

const VERSION: &str = include_str!("../proto/INTERFACE_VERSION");
const MAX_VERSION_LENGTH: usize = 128;

fn parse(version: &str) -> Option<Version> {
    if version.len() > MAX_VERSION_LENGTH {
        return None;
    }
    Version::parse(version).ok()
}

/// The version of the interface this server speaks.
pub fn current() -> &'static str {
    VERSION.trim_end()
}

/// Whether a client written for `client` may command a server that speaks `server`, as semantic
/// versioning defines it: below 1.0.0 and for a pre-release only the same version, otherwise the
/// same major version and a server that is not behind the client's minor one.
pub fn compatible(client: &str, server: &str) -> bool {
    let (Some(client), Some(server)) = (parse(client), parse(server)) else {
        return false;
    };
    let unstable = |version: &Version| version.major == 0 || !version.pre.is_empty();
    if unstable(&client) || unstable(&server) {
        // Precedence ignores build metadata; `==` would compare it.
        client.cmp_precedence(&server).is_eq()
    } else {
        client.major == server.major && server.minor >= client.minor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unstable_version_is_compatible_with_itself_only_whatever_its_build() {
        for (client, server, want) in [
            ("0.0.5", "0.0.5", true),
            ("0.0.5+c", "0.0.5+s", true),
            ("0.0.5", "0.0.6", false),
            ("0.0.5-rc.1", "0.0.5", false),
            ("1.2.0-rc.1", "1.2.0-rc.1+build", true),
        ] {
            assert_eq!(compatible(client, server), want, "{client} / {server}");
        }
    }

    #[test]
    fn a_stable_client_needs_its_major_version_and_a_server_not_behind_its_minor() {
        for (client, server, want) in [
            ("1.2.3", "1.3.0", true),
            ("1.3.0", "1.2.9", false),
            ("1.2.3", "1.2.0", true),
            ("1.2.3", "2.0.0", false),
            ("1.10.0", "1.2.0", false),
        ] {
            assert_eq!(compatible(client, server), want, "{client} / {server}");
        }
    }

    #[test]
    fn a_malformed_version_is_compatible_with_nothing() {
        for version in [
            "",
            "4",
            "v0.0.5",
            "0.0",
            "0.00.5",
            "0.0.5 ",
            "0.0.5-01",
            "0.0.5+",
            "0.0.5-",
            "0.0.5+a+b",
            "0.0.5-rc..1",
        ] {
            assert!(!compatible(version, version), "{version}");
        }
    }

    #[test]
    fn a_version_is_taken_up_to_the_longest_length_and_the_largest_numbers() {
        for version in [
            format!("0.0.5+{}", "a".repeat(122)),
            "18446744073709551615.0.0".to_owned(),
            "0.18446744073709551615.0".to_owned(),
            "0.0.18446744073709551615".to_owned(),
        ] {
            assert!(compatible(&version, &version), "{version}");
        }
        for version in [
            format!("0.0.5+{}", "a".repeat(123)),
            "18446744073709551616.0.0".to_owned(),
            "0.18446744073709551616.0".to_owned(),
            "0.0.18446744073709551616".to_owned(),
        ] {
            assert!(!compatible(&version, &version), "{version}");
        }
    }

    #[test]
    fn the_interfaces_own_version_is_a_version() {
        assert!(parse(current()).is_some());
    }
}
