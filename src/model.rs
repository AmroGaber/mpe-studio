use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleStatus {
    Production,
    Test,
    Development,
}

impl RuleStatus {
    pub fn from_db(value: i32) -> Self {
        match value {
            1 => Self::Production,
            2 => Self::Test,
            _ => Self::Development,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Production => "Production",
            Self::Test => "Test",
            Self::Development => "Development",
        }
    }

    pub fn all() -> [Self; 3] {
        [Self::Production, Self::Test, Self::Development]
    }
}

impl Default for RuleStatus {
    fn default() -> Self {
        Self::Development
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubRule {
    pub id: Option<i32>,
    pub name: String,
    pub common_event: String,
    pub is_custom: bool,
    pub sort_order: i32,
    #[serde(default)]
    pub maps: BTreeMap<String, String>,
}

impl Default for SubRule {
    fn default() -> Self {
        Self {
            id: None,
            name: "New Sub-Rule".into(),
            common_event: String::new(),
            is_custom: true,
            sort_order: 100,
            maps: BTreeMap::new(),
        }
    }
}

impl SubRule {
    pub fn vmid_is_specific(&self) -> bool {
        self.maps
            .get("vmid")
            .map(|v| {
                let t = v.trim();
                !t.is_empty() && t != "*" && t != ".*"
            })
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParserDraft {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub vendor: String,
    pub log_source_type: String,
    pub log_source_types: Vec<String>,
    pub common_event: String,
    pub status: RuleStatus,
    pub description: String,
    pub assembly_regex: String,
    pub base_regex: String,
    pub scratch_pad: String,
    pub is_custom: bool,
    pub is_base_rule: bool,
    pub source_rule_id: Option<i32>,
    #[serde(default)]
    pub sub_rules: Vec<SubRule>,
    #[serde(default)]
    pub sample_logs: Vec<String>,
    #[serde(default)]
    pub guide: String,
}

impl Default for ParserDraft {
    fn default() -> Self {
        Self {
            id: "untitled".into(),
            name: "Untitled Rule".into(),
            author: String::new(),
            version: "1.0.0".into(),
            vendor: String::new(),
            log_source_type: String::new(),
            log_source_types: Vec::new(),
            common_event: String::new(),
            status: RuleStatus::Development,
            description: String::new(),
            assembly_regex: String::new(),
            base_regex: String::new(),
            scratch_pad: String::new(),
            is_custom: true,
            is_base_rule: true,
            source_rule_id: None,
            sub_rules: Vec::new(),
            sample_logs: Vec::new(),
            guide: String::new(),
        }
    }
}

impl ParserDraft {
    pub fn is_pattern_rule(&self) -> bool {
        self.name.to_ascii_lowercase().starts_with("pattern")
    }
}

#[derive(Debug, Clone)]
pub struct CommonEvent {
    pub id: i32,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct LogSourceType {
    pub id: i32,
    pub name: String,
    pub is_system: bool,
}

#[derive(Debug, Clone)]
pub struct RuleSummary {
    pub id: i32,
    pub name: String,
    pub is_base_rule: bool,
    pub base_rule_id: Option<i32>,
    pub status: RuleStatus,
    pub common_event: String,
    pub is_custom: bool,
    pub log_source_types: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedFields {
    pub values: BTreeMap<String, String>,
}

impl ParsedFields {
    pub fn get(&self, key: &str) -> &str {
        self.values.get(key).map(String::as_str).unwrap_or("")
    }
}

#[derive(Debug, Clone)]
pub struct TestRow {
    pub matched: bool,
    pub timed_out: bool,
    pub matched_rule: String,
    pub common_event: String,
    pub log_source_type: String,
    pub log_msg: String,
    pub match_start: Option<usize>,
    pub match_end: Option<usize>,
    pub fields: ParsedFields,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogIndex {
    pub name: String,
    pub parsers: Vec<CatalogEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub id: String,
    pub title: String,
    pub vendor: String,
    pub log_source_type: String,
    pub author: String,
    pub version: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppSettings {
    pub server: String,
    pub database: String,
    pub username: String,
    pub catalog_owner: String,
    pub catalog_repo: String,
    pub catalog_branch: String,
    pub github_username: String,
}

impl AppSettings {
    pub fn with_defaults() -> Self {
        Self {
            server: "localhost".into(),
            database: "LogRhythmEMDB".into(),
            username: String::new(),
            catalog_owner: "AmroGaber".into(),
            catalog_repo: "logrhythm-parsers".into(),
            catalog_branch: "main".into(),
            github_username: String::new(),
        }
    }
}

pub const RESULT_COLUMNS: &[(&str, &str)] = &[
    ("vmid", "VMID"),
    ("vendorinfo", "VendorInfo"),
    ("severity", "Severity"),
    ("sip", "SIP"),
    ("sname", "SName"),
    ("dip", "DIP"),
    ("dname", "DName"),
    ("sport", "SPort"),
    ("dport", "DPort"),
    ("snatip", "SNATIP"),
    ("dnatip", "DNATIP"),
    ("snatport", "SNATPort"),
    ("dnatport", "DNATPort"),
    ("login", "Login"),
    ("account", "Account"),
];
