//! `[http_outbound]`: the operator's extra refused networks.

use ipnet::IpNet;
use serde::Deserialize;
use serde::de::{self, Deserializer, SeqAccess, Visitor};
use std::fmt;

/// The configuration section owned by `stube-egress`.
pub const SECTION: &str = "http_outbound";
/// Keys of the section that hold secrets.
pub const SECRET_KEYS: &[&str] = &[];

/// `[http_outbound]`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct HttpOutboundConfig {
    /// Networks outbound requests must never reach, beyond the non-global
    /// ranges and the server's own interface networks. Use this for the
    /// home's delegated IPv6 prefix or the router's public IPv4 address.
    #[serde(default, deserialize_with = "deserialize_ip_nets")]
    pub deny: Vec<IpNet>,
}

/// Deserializes a list of networks from an array or from an environment string.
/// An empty string or `[]` is an empty list; malformed text is an error.
///
/// # Errors
///
/// Returns the deserializer's error when the value is not an array of CIDR
/// networks or a JSON array of them.
pub fn deserialize_ip_nets<'de, D>(deserializer: D) -> Result<Vec<IpNet>, D::Error>
where
    D: Deserializer<'de>,
{
    struct Networks;

    impl<'de> Visitor<'de> for Networks {
        type Value = Vec<IpNet>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a list of CIDR networks or its JSON array text")
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(Vec::new())
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(Vec::new())
        }

        fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
        where
            A: SeqAccess<'de>,
        {
            let mut networks = Vec::new();
            while let Some(network) = sequence.next_element()? {
                networks.push(network);
            }
            Ok(networks)
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            let trimmed = value.trim();
            if trimmed.is_empty() || trimmed == "[]" {
                return Ok(Vec::new());
            }
            serde_json::from_str::<Vec<IpNet>>(trimmed)
                .map_err(|_| E::custom("expected a JSON array of networks"))
        }

        fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            self.visit_str(&value)
        }
    }

    deserializer.deserialize_any(Networks)
}

impl HttpOutboundConfig {
    /// The section path the server registers.
    pub const SECTION: &'static str = SECTION;
    /// The keys of the section that hold secrets.
    pub const SECRET_KEYS: &'static [&'static str] = SECRET_KEYS;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_text_expects_a_json_array_of_networks_without_the_value() {
        let value = "do-not-repeat-this-network";
        let error = serde_json::from_str::<HttpOutboundConfig>(&format!(r#"{{"deny":"{value}"}}"#))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("expected a JSON array of networks"),
            "{error}"
        );
        assert!(!error.contains(value), "{error}");
    }

    #[test]
    fn parses_deny_list() {
        let config: HttpOutboundConfig =
            serde_json::from_str(r#"{"deny":["2a02:810d::/56","198.51.100.7/32"]}"#).unwrap();
        assert_eq!(config.deny.len(), 2);
        for value in [r#"{"deny":""}"#, r#"{"deny":"[]"}"#, r#"{"deny":[]}"#] {
            let empty: HttpOutboundConfig = serde_json::from_str(value).unwrap();
            assert!(empty.deny.is_empty(), "{value}");
        }
        for value in [
            r#"{"deny":"not-a-network"}"#,
            r#"{"deny":["not-a-network"]}"#,
        ] {
            assert!(
                serde_json::from_str::<HttpOutboundConfig>(value).is_err(),
                "{value}"
            );
        }
    }
}
