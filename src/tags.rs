use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy)]
pub struct ParseTag {
    pub tag: &'static str,
    pub field: &'static str,
    pub default_regex: &'static str,
}

pub const PARSE_TAGS: &[ParseTag] = &[
    ParseTag { tag: "object", field: "Object", default_regex: r"\w+" },
    ParseTag { tag: "objectname", field: "Object Name", default_regex: r"\w+" },
    ParseTag { tag: "objecttype", field: "Object Type", default_regex: r"\w+" },
    ParseTag { tag: "hash", field: "Hash", default_regex: r"\w+" },
    ParseTag { tag: "policy", field: "Policy", default_regex: r"\w+" },
    ParseTag { tag: "result", field: "Result", default_regex: r"\w+" },
    ParseTag { tag: "url", field: "URL", default_regex: r"https?://.+" },
    ParseTag { tag: "useragent", field: "User Agent", default_regex: r"\w+" },
    ParseTag { tag: "responsecode", field: "Response Code", default_regex: r"\w+" },
    ParseTag { tag: "subject", field: "Subject", default_regex: r"\w+" },
    ParseTag { tag: "version", field: "Version", default_regex: r"\w+" },
    ParseTag { tag: "command", field: "Command", default_regex: r"\w+" },
    ParseTag { tag: "reason", field: "Reason", default_regex: r"\w+" },
    ParseTag { tag: "action", field: "Action", default_regex: r"\w+" },
    ParseTag { tag: "status", field: "Status", default_regex: r"\w+" },
    ParseTag { tag: "sessiontype", field: "Session Type", default_regex: r"\w+" },
    ParseTag { tag: "process", field: "Process Name", default_regex: r"\w+" },
    ParseTag { tag: "processid", field: "Process ID", default_regex: r"\d+" },
    ParseTag { tag: "parentprocessid", field: "Parent Process ID", default_regex: r"\w+" },
    ParseTag { tag: "parentprocessname", field: "Parent Process Name", default_regex: r"\w+" },
    ParseTag { tag: "parentprocesspath", field: "Parent Process Path", default_regex: r"\w+" },
    ParseTag { tag: "quantity", field: "Quantity", default_regex: r"[0123456789\.]+" },
    ParseTag { tag: "amount", field: "Amount", default_regex: r"[0123456789\.]+" },
    ParseTag { tag: "size", field: "Size", default_regex: r"[0123456789\.]+" },
    ParseTag { tag: "rate", field: "Rate", default_regex: r"[0123456789\.]+" },
    ParseTag { tag: "session", field: "Session", default_regex: r"\w+" },
    ParseTag { tag: "severity", field: "Severity", default_regex: r"\w+" },
    ParseTag { tag: "vmid", field: "Vendor Message ID", default_regex: r"\w+" },
    ParseTag { tag: "vendorinfo", field: "Vendor Info", default_regex: r"\w+" },
    ParseTag { tag: "threatname", field: "Threat Name", default_regex: r"\w+" },
    ParseTag { tag: "threatid", field: "Threat ID", default_regex: r"\w+" },
    ParseTag { tag: "cve", field: "CVE", default_regex: r"\w+" },
    ParseTag { tag: "smac", field: "MAC Origin", default_regex: r"(\w{2}(:|-|)){6}" },
    ParseTag { tag: "dmac", field: "MAC Impacted", default_regex: r"(\w{2}(:|-|)){6}" },
    ParseTag { tag: "sinterface", field: "Interface Origin", default_regex: r"\w+" },
    ParseTag { tag: "dinterface", field: "Interface Impacted", default_regex: r"\w+" },
    ParseTag {
        tag: "sip",
        field: "IP Origin",
        default_regex: r"\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}",
    },
    ParseTag {
        tag: "dip",
        field: "IP Impacted",
        default_regex: r"\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}",
    },
    ParseTag {
        tag: "snatip",
        field: "NAT IP Origin",
        default_regex: r"\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}",
    },
    ParseTag {
        tag: "dnatip",
        field: "NAT IP Impacted",
        default_regex: r"\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}",
    },
    ParseTag { tag: "sname", field: "Hostname Origin", default_regex: r"([^\s\.]+\.?)+" },
    ParseTag { tag: "dname", field: "Hostname Impacted", default_regex: r"([^\s\.]+\.?)+" },
    ParseTag { tag: "serialnumber", field: "Serial Number", default_regex: r"\w+" },
    ParseTag { tag: "login", field: "User Origin", default_regex: r"\w+" },
    ParseTag { tag: "account", field: "User Impacted", default_regex: r"\w+" },
    ParseTag { tag: "sender", field: "Sender", default_regex: r"[^\s]+@[^\s]+" },
    ParseTag { tag: "recipient", field: "Recipient", default_regex: r"[^\s]+@[^\s]+" },
    ParseTag { tag: "group", field: "Group", default_regex: r"\w+" },
    ParseTag { tag: "domain", field: "Domain Impacted", default_regex: r"\w+" },
    ParseTag { tag: "domainorigin", field: "Domain Origin", default_regex: r"\w+" },
    ParseTag { tag: "protnum", field: "Protocol Number", default_regex: r"\d+" },
    ParseTag { tag: "protname", field: "Protocol Name", default_regex: r"\w+" },
    ParseTag { tag: "sport", field: "Port Origin", default_regex: r"\d+" },
    ParseTag { tag: "dport", field: "Port Impacted", default_regex: r"\d+" },
    ParseTag { tag: "snatport", field: "NAT Port Origin", default_regex: r"\d+" },
    ParseTag { tag: "dnatport", field: "NAT Port Impacted", default_regex: r"\d+" },
    ParseTag { tag: "tag1", field: "Map Tag 1", default_regex: r".*" },
    ParseTag { tag: "tag2", field: "Map Tag 2", default_regex: r".*" },
    ParseTag { tag: "tag3", field: "Map Tag 3", default_regex: r".*" },
    ParseTag { tag: "tag4", field: "Map Tag 4", default_regex: r".*" },
    ParseTag { tag: "tag5", field: "Map Tag 5", default_regex: r".*" },
    ParseTag { tag: "tag6", field: "Map Tag 6", default_regex: r".*" },
    ParseTag { tag: "tag7", field: "Map Tag 7", default_regex: r".*" },
    ParseTag { tag: "tag8", field: "Map Tag 8", default_regex: r".*" },
    ParseTag { tag: "tag9", field: "Map Tag 9", default_regex: r".*" },
    ParseTag { tag: "tag10", field: "Map Tag 10", default_regex: r".*" },
];

pub fn default_regex_for(tag: &str) -> &'static str {
    let key = canonical_tag(tag);
    PARSE_TAGS
        .iter()
        .find(|t| t.tag == key)
        .map(|t| t.default_regex)
        .unwrap_or(r".*?")
}

pub fn canonical_tag(tag: &str) -> String {
    let lower = tag.trim().to_ascii_lowercase();
    if let Some((_, field)) = lower.split_once('.') {
        field.to_string()
    } else {
        lower
    }
}

fn shorthand_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(^|[^?])<([A-Za-z][A-Za-z0-9_.]*)>").expect("shorthand regex"))
}

fn empty_named_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\(\?<([A-Za-z][A-Za-z0-9_.]*)>\)").expect("empty named group regex")
    })
}

/// Expand LogRhythm shorthand tags and empty named groups into a runnable regex.
pub fn assemble_regex(tagged: &str) -> String {
    let expanded = shorthand_re().replace_all(tagged, |caps: &regex::Captures| {
        let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let raw = caps.get(2).map(|m| m.as_str()).unwrap_or("tag");
        let name = sanitize_group_name(raw);
        format!("{prefix}(?<{name}>{})", default_regex_for(raw))
    });
    empty_named_re()
        .replace_all(&expanded, |caps: &regex::Captures| {
            let raw = caps.get(1).map(|m| m.as_str()).unwrap_or("tag");
            let name = sanitize_group_name(raw);
            format!("(?<{name}>{})", default_regex_for(raw))
        })
        .into_owned()
}

pub fn sanitize_group_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect()
}

/// Convert .NET named groups to a form fancy-regex accepts, keeping original names in a map.
pub fn normalize_dotnet_regex(pattern: &str) -> String {
    let assembled = assemble_regex(pattern);
    let named = Regex::new(r"\(\?<([A-Za-z][A-Za-z0-9_.]*)>").expect("named");
    named
        .replace_all(&assembled, |caps: &regex::Captures| {
            let raw = caps.get(1).map(|m| m.as_str()).unwrap_or("g");
            format!("(?<{}>", sanitize_group_name(raw))
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_shorthand_sip() {
        let assembled = assemble_regex(r"src=<sip>");
        assert!(assembled.contains("(?<sip>"));
        assert!(assembled.contains(r"\d{1,3}"));
    }

    #[test]
    fn keeps_overloaded_group() {
        let assembled = assemble_regex(r"user (?<login>[^\s]+)");
        assert_eq!(assembled, r"user (?<login>[^\s]+)");
    }
}
