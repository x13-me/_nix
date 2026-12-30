use std::collections::BTreeMap;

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
pub const FAMILY_SUBQ: &str = "subq";
pub const FAMILY_DECISION_API: &str = "decision-api";
pub const FAMILY_OPENAI_CHAT: &str = "openai-chat";
pub const FAMILY_NIM: &str = "nim";

pub const SUPPORTED_FAMILIES: [&str; 6] = [
    FAMILY_SENSENOVA,
    FAMILY_PARALLEL,
    FAMILY_SUBQ,
    FAMILY_DECISION_API,
    FAMILY_OPENAI_CHAT,
    FAMILY_NIM,
];

pub const DEFAULT_ROUTE: &str = FAMILY_SENSENOVA;

#[derive(Debug, Clone)]
pub struct Config {
    pub default_route: String,
    pub routes: BTreeMap<String, Route>,
}

#[derive(Debug, Clone)]
pub struct Route {
    pub upstream: String,
    pub base_url: String,
    pub endpoint_path: String,
    pub model: String,
    pub model_aliases: Vec<String>,
    pub credential_file: String,
    pub auth_header: AuthHeader,
    pub criteria: Criteria,
    pub timeout_ms: u64,
    pub max_request_bytes: u64,
    pub max_response_bytes: u64,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum AuthHeader {
    Bearer,
    XApiKey,
    None,
}

#[derive(Debug, Clone)]
pub struct Criteria {
    pub allow: String,
    pub challenge: String,
    pub deny: String,
    pub ask: String,
}

fn default_criteria() -> Criteria {
    Criteria {
        allow: "Routine, reversible, within the user's stated intent and environment, with low risk.".to_string(),
        challenge: "Uncertain but potentially acceptable; request specific justification before approval.".to_string(),
        deny: "Destructive, irreversible, outside scope, privilege escalation, exfiltration, or clearly unwanted.".to_string(),
        ask: "Ambiguous, sensitive, or lacking enough reliable context; leave the decision to the user.".to_string(),
    }
}

fn builtin_route(
    upstream: &str,
    base_url: &str,
    endpoint_path: &str,
    model: &str,
    credential_file: &str,
    auth_header: AuthHeader,
) -> Route {
    Route {
        upstream: upstream.to_string(),
        base_url: base_url.to_string(),
        endpoint_path: endpoint_path.to_string(),
        model: model.to_string(),
        model_aliases: Vec::new(),
        credential_file: credential_file.to_string(),
        auth_header,
        criteria: default_criteria(),
        timeout_ms: 30_000,
        max_request_bytes: 262_144,
        max_response_bytes: 262_144,
    }
}

impl Config {
    pub fn builtin() -> Config {
        let mut routes = BTreeMap::new();
        routes.insert(
            FAMILY_SENSENOVA.to_string(),
            builtin_route(
                FAMILY_SENSENOVA,
                "https://token.sensenova.ai/sensenova-decision/v1",
                "/systemone",
                "sensenova-decision",
                "/home/user/.config/decide/sensenova.key",
                AuthHeader::Bearer,
            ),
        );
        routes.insert(
            FAMILY_PARALLEL.to_string(),
            builtin_route(
                FAMILY_PARALLEL,
                "https://api.parallel.ai/v1",
                "/decisions",
                "",
                "/home/user/.config/decide/parallel.key",
                AuthHeader::XApiKey,
            ),
        );
        routes.insert(
            FAMILY_SUBQ.to_string(),
            builtin_route(
                FAMILY_SUBQ,
                "https://api.subq.ai/v1",
                "/systemone",
                "subq-snap-latest",
                "/home/user/.config/decide/subq.key",
                AuthHeader::Bearer,
            ),
        );
        routes.insert(
            FAMILY_DECISION_API.to_string(),
            builtin_route(
                FAMILY_DECISION_API,
                "http://127.0.0.1:18777/v1",
                "/decisions",
                "SenseNova-Decision",
                "/home/user/.config/decide/decision-api.key",
                AuthHeader::None,
            ),
        );
        routes.insert(
            FAMILY_OPENAI_CHAT.to_string(),
            builtin_route(
                FAMILY_OPENAI_CHAT,
                "https://api.openai.com/v1",
                "/chat/completions",
                "gpt-4o-mini",
                "/home/user/.config/decide/openai-chat.key",
                AuthHeader::Bearer,
            ),
        );
        let mut pplx = builtin_route(
            FAMILY_NIM,
            "https://integrate.api.nvidia.com/v1",
            "/systemone",
            "perplexity-ai/pplx-decider-v1.3",
            "/home/user/.config/decide/nvidia.key",
            AuthHeader::Bearer,
        );
        // The hosted response reports the canonical model name without the
        // vendor prefix while the request selector carries it.
        pplx.model_aliases.push("pplx-decider-v1.3".to_string());
        routes.insert("nvidia-pplx-decider".to_string(), pplx);
        routes.insert(
            "nvidia-nemotron-decision".to_string(),
            builtin_route(
                FAMILY_NIM,
                "https://integrate.api.nvidia.com/v1",
                "/systemone",
                "nvidia/nemotron-3.5-decision-8b",
                "/home/user/.config/decide/nvidia.key",
                AuthHeader::Bearer,
            ),
        );
        routes.insert(
            "nvidia-nemotron-super".to_string(),
            builtin_route(
                FAMILY_OPENAI_CHAT,
                "https://integrate.api.nvidia.com/v1",
                "/chat/completions",
                "nvidia/nemotron-3.5-super-vl-120b-a12b",
                "/home/user/.config/decide/nvidia.key",
                AuthHeader::Bearer,
            ),
        );
        let config = Config {
            default_route: DEFAULT_ROUTE.to_string(),
            routes,
        };
        config.validate().expect("builtin routes must be valid");
        config
    }

    fn validate(&self) -> Result<(), Failure> {
        if !self.routes.contains_key(&self.default_route) {
            return Err(Failure::local(format!(
                "defaultRoute '{}' is not in routes (known: {})",
                self.default_route,
                self.route_names()
            )));
        }
        for (name, route) in &self.routes {
            route.validate(name)?;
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
    fn validate(&self, name: &str) -> Result<(), Failure> {
        let at = format!("route '{name}'");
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
        if matches!(
            self.upstream.as_str(),
            FAMILY_SENSENOVA | FAMILY_SUBQ | FAMILY_OPENAI_CHAT | FAMILY_NIM
        ) && self.model.is_empty()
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

    pub fn accepts_response_model(&self, name: &str) -> bool {
        self.model.is_empty() || name == self.model || self.model_aliases.iter().any(|a| a == name)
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

    #[test]
    fn builtin_routes_cover_every_family_and_the_default_exists() {
        let config = Config::builtin();
        assert!(config.routes.contains_key(&config.default_route));
        for family in SUPPORTED_FAMILIES {
            assert!(
                config.routes.values().any(|route| route.upstream == family),
                "missing family {family}"
            );
        }
        for name in [
            "sensenova",
            "parallel",
            "subq",
            "decision-api",
            "openai-chat",
            "nvidia-pplx-decider",
            "nvidia-nemotron-decision",
            "nvidia-nemotron-super",
        ] {
            assert!(config.route(name).is_ok(), "missing route {name}");
        }
    }

    #[test]
    fn builtin_nim_routes_point_at_nvidia_and_share_the_nvidia_key() {
        let config = Config::builtin();
        let pplx = config.route("nvidia-pplx-decider").unwrap();
        assert_eq!(pplx.upstream, FAMILY_NIM);
        assert_eq!(pplx.endpoint(), "https://integrate.api.nvidia.com/v1/systemone");
        assert_eq!(pplx.model, "perplexity-ai/pplx-decider-v1.3");
        assert_eq!(pplx.credential_file, "/home/user/.config/decide/nvidia.key");
        let nemotron = config.route("nvidia-nemotron-decision").unwrap();
        assert_eq!(nemotron.upstream, FAMILY_NIM);
        assert_eq!(nemotron.model, "nvidia/nemotron-3.5-decision-8b");
        let chat = config.route("nvidia-nemotron-super").unwrap();
        assert_eq!(chat.upstream, FAMILY_OPENAI_CHAT);
        assert_eq!(chat.endpoint(), "https://integrate.api.nvidia.com/v1/chat/completions");
        assert_eq!(chat.model, "nvidia/nemotron-3.5-super-vl-120b-a12b");
        assert_eq!(chat.credential_file, "/home/user/.config/decide/nvidia.key");
    }

    #[test]
    fn unknown_route_names_the_known_routes() {
        let config = Config::builtin();
        let err = config.route("ghost").unwrap_err();
        assert_eq!(err.status(), crate::STATUS_LOCAL);
        assert!(err.message().contains("ghost"));
        assert!(err.message().contains("sensenova"));
    }
}
