//! Normalized provider policy refusals for the mobile reducer and chat UI.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderBlock {
    Refusal,
    Screening,
}

impl ProviderBlock {
    pub const TITLE: &'static str = "Blocked by provider policy";
    pub const SYMBOL: &'static str = "⚠";

    pub fn detail(self) -> &'static str {
        match self {
            Self::Refusal => "The model provider declined to answer this request.",
            Self::Screening => "The model provider rejected this request during content safety screening.",
        }
    }

    pub fn from_detail(detail: &str) -> Option<Self> {
        [Self::Refusal, Self::Screening]
            .into_iter()
            .find(|block| block.detail() == detail)
    }

    pub fn from_stop_reason(reason: &str) -> Option<Self> {
        match reason {
            "refusal" => Some(Self::Refusal),
            "content_filter" | "content_policy_violation" | "cyber_policy" => Some(Self::Screening),
            _ => None,
        }
    }

    pub fn from_stop(reason: Option<&str>, message: &str) -> Option<Self> {
        if message.starts_with("hosted turn not replayable:") {
            return None;
        }
        reason.and_then(Self::from_stop_reason).or_else(|| Self::from_error(message))
    }

    pub fn from_error(message: &str) -> Option<Self> {
        let message = message.strip_prefix("Stream error: ").unwrap_or(message);
        if let Some(block) = Self::from_detail(message) {
            return Some(block);
        }
        if message.starts_with("The model provider rejected the input during content safety screening (HTTP ") {
            return Some(Self::Screening);
        }
        let (header, detail) = message.split_once(": ")?;
        if detail.starts_with("hosted turn not replayable:") {
            return None;
        }
        if header.starts_with("OpenAI API error ") {
            let body: serde_json::Value = serde_json::from_str(detail).ok()?;
            return Self::from_stop_reason(body.get("error")?.get("code")?.as_str()?);
        }
        let code = header.strip_prefix("invalid_request (")
            .or_else(|| header.strip_prefix("invalid_request_error ("))
            .and_then(|code| code.strip_suffix(')'))
            .unwrap_or(header);
        Self::from_stop_reason(code)
    }
}
