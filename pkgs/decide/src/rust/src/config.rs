// Strict route config. Everything is parsed once at load: after
// `Config::load` a route is either fully usable or the load failed, so no
// later code re-checks shapes (parse, don't validate).

use std::path::Path;

use serde::Deserialize;

use crate::failure::Failure;

const TIMEOUT_MIN_MS: u64 = 1;
const TIMEOUT_MAX_MS: u64 = 600_000;
const REQUEST_CAP_MIN: u64 = 1024;
const RESPONSE_CAP_MIN: u64 = 128;
const CAP_MAX: u64 = 8 * 1024 * 1024;

/// Supported upstream families. Every route names exactly one; there is no
/// dynamic provider selection or failover.
pub const FAMILY_SENSENOVA: &str = "sensenova";
pub const FAMILY_PARALLEL: &str = "parallel";
pub const FAMILY_DECISION_API: &str = "decision-api";
pub const FAMILY_OPENAI_CHAT: &str = "openai-chat";

pub const SUPPORTED_FAMILIES: [&str; 4] = [
    FAMILY_SENSENOVA,
    FAMILY_PARALLEL,
    FAMILY_DECISION_API,
    FAMILY_OPENAI_CHAT,
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Config {
    #[serde(default, rename = "defaultRoute")]
    pub default_route: Option<String>,
    pub routes: std::collections::BTreeMap<String, Route>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Route {
    pub upstream: String,
    pub base_url: String,
    pub endpoint_path: String,
    pub model: String,
    pub credential_file: String,
    pub auth_header: AuthHeader,
    pub criteria: Criteria,
    pub timeout_ms: u64,
    pub max_request_bytes: u64,
    pub max_response_bytes: u64,
}

#[derive(Debug, Deserialize, PartialEq, Eq, Clone, Copy)]
pub enum AuthHeader {
    #[serde(rename = "bearer")]
    Bearer,
    #[serde(rename = "x-api-key")]
    XApiKey,
    #[serde(rename = "none")]
    None,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Criteria {
    pub allow: String,
    pub challenge: String,
    pub deny: String,
    pub ask: String,
}

impl Config {
    /// Loads and fully validates a route config from an absolute path.
    pub fn load(path: &str) -> Result<Config, Failure> {
        if !path.starts_with('/') {
            return Err(Failure::local(format!(
                "config path must be absolute, got '{path}'"
            )));
        }
        let bytes = std::fs::read_to_string(Path::new(path))
            .map_err(|e| Failure::local(format!("cannot read config {path}: {e}")))?;
        let config: Config = serde_json::from_str(&bytes)
            .map_err(|e| Failure::local(format!("invalid config {path}: {e}")))?;
        config.validate(path)?;
        Ok(config)
    }

    fn validate(&self, path: &str) -> Result<(), Failure> {
        if self.routes.is_empty() {
            return Err(Failure::local(format!(
                "invalid config {path}: routes must define at least one route"
            )));
        }
        if let Some(default) = &self.default_route {
            if !self.routes.contains_key(default) {
                return Err(Failure::local(format!(
                    "invalid config {path}: defaultRoute '{default}' is not in routes (known: {})",
                    self.route_names()
                )));
            }
        }
        for (name, route) in &self.routes {
            route.validate(path, name)?;
        }
        Ok(())
    }

    pub fn route_names(&self) -> String {
        self.routes.keys().cloned().collect::<Vec<_>>().join(", ")
    }

    /// The one route this process may talk to; no fallback, ever.
    pub fn route(&self, name: &str) -> Result<&Route, Failure> {
        self.routes.get(name).ok_or_else(|| {
            Failure::local(format!(
                "unknown route '{name}' (known: {})",
                self.route_names()
            ))
        })
    }
}

impl Route {
    fn validate(&self, config_path: &str, name: &str) -> Result<(), Failure> {
        let at = format!("invalid config {config_path}: route '{name}'");
        if !SUPPORTED_FAMILIES.contains(&self.upstream.as_str()) {
            return Err(Failure::local(format!(
                "{at}: upstream must be one of {} (got '{}')",
                SUPPORTED_FAMILIES.join(", "),
                self.upstream
            )));
        }
        let criteria_present = [
            &self.criteria.allow,
            &self.criteria.challenge,
            &self.criteria.deny,
            &self.criteria.ask,
        ]
        .iter()
        .all(|c| !c.is_empty());
        if !criteria_present {
            return Err(Failure::local(format!(
                "{at}: criteria.allow/challenge/deny/ask must all be nonempty strings"
            )));
        }
        validate_endpoint(&self.base_url, &self.endpoint_path)
            .map_err(|m| Failure::local(format!("{at}: {m}")))?;
        if !self.credential_file.starts_with('/') {
            return Err(Failure::local(format!(
                "{at}: credentialFile must be an absolute path, got '{}'",
                self.credential_file
            )));
        }
        if matches!(self.upstream.as_str(), FAMILY_SENSENOVA | FAMILY_OPENAI_CHAT)
            && self.model.is_empty()
        {
            return Err(Failure::local(format!(
                "{at}: model must be nonempty for upstream '{}'",
                self.upstream
            )));
        }
        if !(TIMEOUT_MIN_MS..=TIMEOUT_MAX_MS).contains(&self.timeout_ms) {
            return Err(Failure::local(format!(
                "{at}: timeoutMs must be {TIMEOUT_MIN_MS}..={TIMEOUT_MAX_MS}, got {}",
                self.timeout_ms
            )));
        }
        if !(REQUEST_CAP_MIN..=CAP_MAX).contains(&self.max_request_bytes) {
            return Err(Failure::local(format!(
                "{at}: maxRequestBytes must be {REQUEST_CAP_MIN}..={CAP_MAX}, got {}",
                self.max_request_bytes
            )));
        }
        if !(RESPONSE_CAP_MIN..=CAP_MAX).contains(&self.max_response_bytes) {
            return Err(Failure::local(format!(
                "{at}: maxResponseBytes must be {RESPONSE_CAP_MIN}..={CAP_MAX}, got {}",
                self.max_response_bytes
            )));
        }
        Ok(())
    }

    /// The fixed endpoint URL, baseUrl + endpointPath.
    pub fn endpoint(&self) -> String {
        format!(
            "{}/{}",
            self.base_url.trim_end_matches('/'),
            self.endpoint_path.trim_start_matches('/')
        )
    }
}

fn validate_endpoint(base_url: &str, endpoint_path: &str) -> Result<(), String> {
    if !endpoint_path.starts_with('/') || endpoint_path.len() < 2 {
        return Err("endpointPath must start with '/' and be nonempty".to_string());
    }
    if endpoint_path.contains('?') || endpoint_path.contains('#') {
        return Err("endpointPath must be a fixed path without query or fragment".to_string());
    }
    // The real authority: parse the actual joined endpoint, then judge the
    // parsed URL. String prefixes cannot carry this: userinfo tricks like
    // http://127.0.0.1:80@evil.invalid/ would pass a naive prefix check.
    let joined = format!(
        "{}/{}",
        base_url.trim_end_matches('/'),
        endpoint_path.trim_start_matches('/')
    );
    let url = reqwest::Url::parse(&joined)
        .map_err(|e| format!("baseUrl/endpointPath do not form a URL: {e}"))?;
    let scheme = url.scheme();
    if scheme != "https" && !(scheme == "http" && is_loopback_host(url.host_str().unwrap_or(""))) {
        return Err("baseUrl must be https:// (http is only for a loopback host)".to_string());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("baseUrl must carry no user info".to_string());
    }
    if url.query().is_some() {
        return Err("the fixed endpoint must carry no query".to_string());
    }
    if url.fragment().is_some() {
        return Err("the fixed endpoint must carry no fragment".to_string());
    }
    Ok(())
}

/// Loopback by the parsed host only. IPv6 loopback keeps its brackets in
/// host_str(); userinfo is judged separately, so a URL like
/// http://127.0.0.1:80@evil.invalid/ parses to the non-loopback host
/// evil.invalid and never reaches this check.
fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Scratch;

    fn route_json() -> String {
        let mut r = String::new();
        r.push_str("{\"upstream\":\"openai-chat\",\"baseUrl\":\"https://api.example.test/v1\",");
        r.push_str("\"endpointPath\":\"/chat/completions\",\"model\":\"test-model\",");
        r.push_str("\"credentialFile\":\"/tmp/dt-dummy/dummy.key\",\"authHeader\":\"bearer\",");
        r.push_str("\"criteria\":{\"allow\":\"a\",\"challenge\":\"c\",\"deny\":\"d\",\"ask\":\"q\"},");
        r.push_str("\"timeoutMs\":30000,\"maxRequestBytes\":262144,\"maxResponseBytes\":262144}");
        r
    }

    fn config_str(route: &str) -> String {
        format!("{{\"routes\":{{\"main\":{route}}}}}")
    }

    fn write_config(scratch: &Scratch, name: &str, body: &str) -> String {
        let path = scratch.path(name);
        std::fs::write(&path, body).unwrap();
        path.to_str().unwrap().to_string()
    }

    #[test]
    fn loads_minimal_config() {
        let scratch = Scratch::new("cfg-minimal");
        let path = write_config(&scratch, "ok.json", &config_str(&route_json()));
        let cfg = Config::load(&path).unwrap();
        let route = cfg.route("main").unwrap();
        assert_eq!(route.upstream, "openai-chat");
        assert_eq!(route.endpoint(), "https://api.example.test/v1/chat/completions");
        assert_eq!(route.auth_header, AuthHeader::Bearer);
        assert!(cfg.route("missing").is_err());
    }

    #[test]
    fn accepts_every_supported_family() {
        for family in SUPPORTED_FAMILIES {
            let scratch = Scratch::new("cfg-families");
            let route = route_json().replace("openai-chat", family);
            let path = write_config(&scratch, "family.json", &config_str(&route));
            let cfg = Config::load(&path).unwrap();
            assert_eq!(cfg.route("main").unwrap().upstream, family);
        }
    }

    #[test]
    fn model_is_optional_only_for_native_routes_that_allow_it() {
        for family in [FAMILY_PARALLEL, FAMILY_DECISION_API] {
            let scratch = Scratch::new("cfg-optional-model");
            let route = route_json()
                .replace("openai-chat", family)
                .replace("\"model\":\"test-model\"", "\"model\":\"\"");
            let path = write_config(&scratch, "optional.json", &config_str(&route));
            assert!(Config::load(&path).is_ok(), "{family}");
        }
        for family in [FAMILY_SENSENOVA, FAMILY_OPENAI_CHAT] {
            let scratch = Scratch::new("cfg-required-model");
            let route = route_json()
                .replace("openai-chat", family)
                .replace("\"model\":\"test-model\"", "\"model\":\"\"");
            let path = write_config(&scratch, "required.json", &config_str(&route));
            assert!(Config::load(&path).is_err(), "{family}");
        }
    }

    #[test]
    fn default_route_must_exist() {
        let scratch = Scratch::new("cfg-default");
        let body = format!("{{\"defaultRoute\":\"ghost\",\"routes\":{{\"main\":{}}}}}", route_json());
        let path = write_config(&scratch, "bad-default.json", &body);
        let err = Config::load(&path).unwrap_err();
        assert_eq!(err.status(), crate::STATUS_LOCAL);
        assert!(err.message().contains("ghost"));
    }

    #[test]
    fn rejects_unknown_fields() {
        let scratch = Scratch::new("cfg-unknown");
        let path = write_config(
            &scratch,
            "unknown-field.json",
            &config_str(&route_json().replace("}", ",\"extra\":1}")),
        );
        assert!(Config::load(&path).is_err());
    }

    #[test]
    fn rejects_plain_http_upstream() {
        let scratch = Scratch::new("cfg-plain-http");
        let path = write_config(
            &scratch,
            "plain-http.json",
            &config_str(&route_json().replace("https://api.example.test", "http://api.example.test")),
        );
        let err = Config::load(&path).unwrap_err();
        assert!(err.message().contains("https://"));
    }

    #[test]
    fn allows_loopback_http_for_tests() {
        let scratch = Scratch::new("cfg-loopback");
        let path = write_config(
            &scratch,
            "loopback.json",
            &config_str(&route_json().replace("https://api.example.test", "http://127.0.0.1")),
        );
        assert!(Config::load(&path).is_ok());
    }

    #[test]
    fn rejects_out_of_range_bounds() {
        let scratch = Scratch::new("cfg-bounds");
        for (name, patch) in [
            ("timeout.json", ("\"timeoutMs\":30000", "\"timeoutMs\":0")),
            ("cap.json", ("\"maxRequestBytes\":262144", "\"maxRequestBytes\":10")),
            ("respcap.json", ("\"maxResponseBytes\":262144", "\"maxResponseBytes\":0")),
        ] {
            let path = write_config(
                &scratch,
                name,
                &config_str(&route_json().replace(patch.0, patch.1)),
            );
            assert!(Config::load(&path).is_err(), "{name}");
        }
    }

    #[test]
    fn rejects_relative_config_path() {
        let err = Config::load("relative.json").unwrap_err();
        assert!(err.message().contains("absolute"));
    }

    #[test]
    fn rejects_empty_criteria() {
        let scratch = Scratch::new("cfg-criteria");
        let path = write_config(
            &scratch,
            "empty-criteria.json",
            &config_str(&route_json().replace("\"allow\":\"a\"", "\"allow\":\"\"")),
        );
        assert!(Config::load(&path).is_err());
    }

    #[test]
    fn rejects_unknown_family() {
        let scratch = Scratch::new("cfg-family");
        let path = write_config(
            &scratch,
            "bad-family.json",
            &config_str(&route_json().replace("openai-chat", "openai-responses")),
        );
        let err = Config::load(&path).unwrap_err();
        assert!(err.message().contains("openai-chat"));
    }

    #[test]
    fn rejects_empty_routes_object() {
        let scratch = Scratch::new("cfg-empty-routes");
        let path = write_config(&scratch, "empty-routes.json", "{\"routes\":{}}");
        let err = Config::load(&path).unwrap_err();
        assert!(err.message().contains("at least one route"));
    }

    #[test]
    fn rejects_relative_credential_file() {
        let scratch = Scratch::new("cfg-cred-rel");
        let path = write_config(
            &scratch,
            "cred.json",
            &config_str(&route_json().replace("/tmp/dt-dummy/dummy.key", "relative/dummy.key")),
        );
        let err = Config::load(&path).unwrap_err();
        assert!(err.message().contains("absolute"));
    }

    #[test]
    fn rejects_endpoint_path_with_query() {
        let scratch = Scratch::new("cfg-endpoint");
        let path = write_config(
            &scratch,
            "query.json",
            &config_str(&route_json().replace("/chat/completions", "/chat/completions?x=1")),
        );
        let err = Config::load(&path).unwrap_err();
        assert!(err.message().contains("query"));
    }

    #[test]
    fn rejects_userinfo_loopback_bypass() {
        // A naive prefix check reads 127.0.0.1 from the userinfo; the
        // parsed host is evil.invalid, so these must be rejected.
        for base in [
            "http://127.0.0.1:80@evil.invalid",
            "http://localhost:80@evil.invalid",
        ] {
            let scratch = Scratch::new("cfg-userinfo-bypass");
            let body = config_str(&route_json().replace("https://api.example.test/v1", base));
            let path = write_config(&scratch, "bypass.json", &body);
            let err = Config::load(&path).unwrap_err();
            assert!(
                err.message().contains("https://"),
                "base {base}: {}",
                err.message()
            );
        }
    }

    #[test]
    fn rejects_https_with_userinfo() {
        let scratch = Scratch::new("cfg-https-userinfo");
        let body = config_str(
            &route_json().replace("https://api.example.test", "https://user:pass@api.example.test"),
        );
        let path = write_config(&scratch, "userinfo.json", &body);
        let err = Config::load(&path).unwrap_err();
        assert!(err.message().contains("user info"), "got: {}", err.message());
        assert!(!err.message().contains("pass"), "error leaked the password: {}", err.message());
    }

    #[test]
    fn accepts_ipv6_loopback_http() {
        let scratch = Scratch::new("cfg-ipv6-loopback");
        let body = config_str(&route_json().replace("https://api.example.test", "http://[::1]"));
        let path = write_config(&scratch, "ipv6.json", &body);
        assert!(Config::load(&path).is_ok());
    }

    #[test]
    fn rejects_query_or_fragment_in_base_url() {
        for (base, word) in [
            ("https://api.example.test/v1?token=secret", "query"),
            ("https://api.example.test/v1#secret", "fragment"),
        ] {
            let scratch = Scratch::new("cfg-query-fragment");
            let body = config_str(&route_json().replace("https://api.example.test/v1", base));
            let path = write_config(&scratch, "qf.json", &body);
            let err = Config::load(&path).unwrap_err();
            assert!(err.message().contains(word), "base {base}: {}", err.message());
            assert!(!err.message().contains("secret"), "error leaked config data: {}", err.message());
        }
    }

    #[test]
    fn accepts_ported_loopback_and_plain_https() {
        let scratch = Scratch::new("cfg-ports");
        for base in ["http://127.0.0.1:8787", "https://api.example.test:8443/v1"] {
            let body = config_str(&route_json().replace("https://api.example.test/v1", base));
            let path = write_config(&scratch, "ports.json", &body);
            assert!(Config::load(&path).is_ok(), "base {base}");
        }
    }
}
