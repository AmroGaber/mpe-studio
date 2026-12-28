use crate::model::{ParsedFields, ParserDraft, SubRule, TestRow};
use crate::tags::{canonical_tag, normalize_dotnet_regex, sanitize_group_name};
use anyhow::{anyhow, Result};
use fancy_regex::Regex;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

pub fn compile_regex(pattern: &str) -> Result<Regex> {
    let normalized = normalize_dotnet_regex(pattern);
    Regex::new(&normalized).map_err(|e| anyhow!("Invalid regex: {e}"))
}

pub fn test_draft(draft: &ParserDraft, logs: &[String], timeout_ms: u64) -> Vec<TestRow> {
    logs.iter()
        .map(|log| test_one(draft, log, timeout_ms))
        .collect()
}

pub fn test_one(draft: &ParserDraft, log: &str, timeout_ms: u64) -> TestRow {
    let pattern = if draft.base_regex.trim().is_empty() {
        draft.assembly_regex.as_str()
    } else {
        draft.base_regex.as_str()
    };

    match match_with_timeout(pattern, log, timeout_ms) {
        Ok(Some(hit)) => {
            let mut fields = hit.fields;
            let mut matched_rule = draft.name.clone();
            let mut common_event = draft.common_event.clone();

            if let Some(sub) = first_matching_subrule(draft, &fields) {
                matched_rule = sub.name.clone();
                if !sub.common_event.trim().is_empty() {
                    common_event = sub.common_event.clone();
                }
            } else if draft.is_pattern_rule() {
                return TestRow {
                    matched: false,
                    timed_out: false,
                    matched_rule: String::new(),
                    common_event: String::new(),
                    log_source_type: draft.log_source_type.clone(),
                    log_msg: log.to_string(),
                    match_start: Some(hit.start),
                    match_end: Some(hit.end),
                    fields,
                    error: Some("Pattern rule matched, but no sub-rule classified the log.".into()),
                };
            }

            apply_subrule_maps_preview(&mut fields);

            TestRow {
                matched: true,
                timed_out: false,
                matched_rule,
                common_event,
                log_source_type: draft.log_source_type.clone(),
                log_msg: log.to_string(),
                match_start: Some(hit.start),
                match_end: Some(hit.end),
                fields,
                error: None,
            }
        }
        Ok(None) => TestRow {
            matched: false,
            timed_out: false,
            matched_rule: String::new(),
            common_event: String::new(),
            log_source_type: draft.log_source_type.clone(),
            log_msg: log.to_string(),
            match_start: None,
            match_end: None,
            fields: ParsedFields::default(),
            error: None,
        },
        Err(err) => {
            let timed_out = err.to_string().contains("timed out");
            TestRow {
                matched: false,
                timed_out,
                matched_rule: String::new(),
                common_event: String::new(),
                log_source_type: draft.log_source_type.clone(),
                log_msg: log.to_string(),
                match_start: None,
                match_end: None,
                fields: ParsedFields::default(),
                error: Some(err.to_string()),
            }
        }
    }
}

struct MatchHit {
    start: usize,
    end: usize,
    fields: ParsedFields,
}

fn match_with_timeout(pattern: &str, log: &str, timeout_ms: u64) -> Result<Option<MatchHit>> {
    let pattern = pattern.to_string();
    let log = log.to_string();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = (|| {
            let re = compile_regex(&pattern)?;
            match re.captures(&log) {
                Ok(Some(caps)) => {
                    let whole = caps.get(0).unwrap();
                    let mut fields = ParsedFields::default();
                    for name in re.capture_names().flatten() {
                        if let Some(m) = caps.name(name) {
                            let value = m.as_str().to_string();
                            fields.values.insert(name.to_string(), value.clone());
                            let canonical = canonical_tag(name);
                            fields.values.entry(canonical).or_insert(value);
                        }
                    }
                    Ok(Some(MatchHit {
                        start: whole.start(),
                        end: whole.end(),
                        fields,
                    }))
                }
                Ok(None) => Ok(None),
                Err(e) => Err(anyhow!("Regex engine error: {e}")),
            }
        })();
        let _ = tx.send(result);
    });

    match rx.recv_timeout(Duration::from_millis(timeout_ms.max(50))) {
        Ok(result) => result,
        Err(_) => Err(anyhow!("Regex evaluation timed out after {timeout_ms} ms")),
    }
}

fn sorted_subrules(draft: &ParserDraft) -> Vec<&SubRule> {
    let mut rules: Vec<&SubRule> = draft.sub_rules.iter().collect();
    rules.sort_by_key(|r| {
        let custom_rank = if r.is_custom { 0 } else { 1 };
        let vmid_rank = if r.vmid_is_specific() { 0 } else { 1 };
        (custom_rank, vmid_rank, r.sort_order)
    });
    rules
}

fn first_matching_subrule<'a>(draft: &'a ParserDraft, fields: &ParsedFields) -> Option<&'a SubRule> {
    sorted_subrules(draft)
        .into_iter()
        .find(|sub| subrule_matches(sub, fields))
}

fn subrule_matches(sub: &SubRule, fields: &ParsedFields) -> bool {
    if sub.maps.is_empty() {
        return true;
    }
    sub.maps.iter().all(|(tag, expected)| {
        let expected = expected.trim();
        if expected.is_empty() || expected == "*" {
            return true;
        }
        let actual = fields.get(&canonical_tag(tag));
        if actual.is_empty() {
            return false;
        }
        if actual == expected {
            return true;
        }
        match Regex::new(expected) {
            Ok(re) => re.is_match(actual).unwrap_or(false),
            Err(_) => actual.eq_ignore_ascii_case(expected),
        }
    })
}

fn apply_subrule_maps_preview(fields: &mut ParsedFields) {
    // Dual tags such as tag2.login already copied onto the canonical field during capture.
    let extras: Vec<(String, String)> = fields
        .values
        .iter()
        .filter_map(|(k, v)| {
            let canon = canonical_tag(k);
            if canon != *k {
                Some((canon, v.clone()))
            } else {
                None
            }
        })
        .collect();
    for (k, v) in extras {
        fields.values.entry(k).or_insert(v);
    }
}

pub fn highlight_parts(log: &str, start: Option<usize>, end: Option<usize>) -> (String, String, String) {
    match (start, end) {
        (Some(s), Some(e)) if s <= e && e <= log.len() && log.is_char_boundary(s) && log.is_char_boundary(e) => {
            (log[..s].to_string(), log[s..e].to_string(), log[e..].to_string())
        }
        _ => (String::new(), String::new(), log.to_string()),
    }
}

pub fn group_name_for_insert(tag: &str) -> String {
    sanitize_group_name(tag)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ParserDraft, RuleStatus, SubRule};
    use std::collections::BTreeMap;

    fn sample_draft() -> ParserDraft {
        let mut draft = ParserDraft::default();
        draft.name = "SQL Server Authentication".into();
        draft.common_event = "Authentication Activity".into();
        draft.log_source_type = "Microsoft SQL Server".into();
        draft.status = RuleStatus::Development;
        draft.base_regex = r"COMP=(?<dname>[^\s]+)\s+SORC=MSSQLSERVER\s+CATG=.+?\s+EVID=17055\s+MESG=(?<tag1>18453|18454|18455|18456).+?user\s+''(?<login>[^']+)''".into();
        draft.sample_logs = vec![
            r"6/18/2007 2:36 PM TYPE=Information USER=NT AUTHORITY\SYSTEM COMP=DBSERVER SORC=MSSQLSERVER CATG=Logon EVID=17055 MESG=18453 : Login succeeded for  user ''NT AUTHORITY\SYSTEM''. Connection: Trusted.".into(),
        ];
        let mut maps = BTreeMap::new();
        maps.insert("tag1".into(), "18453".into());
        maps.insert("tag2".into(), "*".into());
        draft.sub_rules.push(SubRule {
            name: "MS-AppLog Msg 18453: Successful Authentication".into(),
            common_event: "Authentication Success".into(),
            maps,
            ..SubRule::default()
        });
        draft
    }

    #[test]
    fn parses_sample_sql_log() {
        let draft = sample_draft();
        let rows = test_draft(&draft, &draft.sample_logs, 1000);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].matched, "{:?}", rows[0].error);
        assert_eq!(rows[0].fields.get("dname"), "DBSERVER");
        assert_eq!(rows[0].fields.get("tag1"), "18453");
        assert_eq!(rows[0].fields.get("login"), r"NT AUTHORITY\SYSTEM");
        assert_eq!(
            rows[0].matched_rule,
            "MS-AppLog Msg 18453: Successful Authentication"
        );
        assert_eq!(rows[0].common_event, "Authentication Success");
    }

    #[test]
    fn shorthand_sip_matches() {
        let mut draft = ParserDraft::default();
        draft.base_regex = r"src=<sip> dst=<dip>".into();
        let rows = test_draft(&draft, &["src=10.1.2.3 dst=192.168.0.8".into()], 500);
        assert!(rows[0].matched, "{:?}", rows[0].error);
        assert_eq!(rows[0].fields.get("sip"), "10.1.2.3");
        assert_eq!(rows[0].fields.get("dip"), "192.168.0.8");
    }
}
