use crate::db::{DbRule, DbSubRule};
use crate::llx::ImportedLog;
use crate::model::RuleStatus;
use crate::tags::{default_regex_for, PARSE_TAGS};
use anyhow::{anyhow, Result};
use fancy_regex::{Regex, RegexBuilder};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default)]
pub struct Capture {
    pub name: String,
    pub value: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Default)]
pub struct ResultRow {
    pub matched: bool,
    pub timed_out: bool,
    pub matched_rule: String,
    pub base_rule: String,
    pub base_rule_id: Option<i32>,
    pub subrule_id: Option<i32>,
    pub common_event: String,
    pub source_type: String,
    pub start: Option<usize>,
    pub end: Option<usize>,
    pub captures: Vec<Capture>,
    pub error: Option<String>,
    pub regex: Arc<String>,
}

impl ResultRow {
    pub fn field(&self, name: &str) -> &str {
        self.captures.iter().find(|c| c.name.eq_ignore_ascii_case(name))
            .map(|c| c.value.as_str()).unwrap_or("")
    }
}

#[derive(Debug, Clone, Default)]
pub struct Summary {
    pub total_time: Duration,
    pub processed: usize,
    pub matched: usize,
    pub unmatched: usize,
    pub timed_out: usize,
    pub errors: usize,
    pub regex_time: [Duration; 3],
    pub rule_time: [Duration; 3],
    pub regex_counts: [usize; 3],
    pub cancelled: bool,
    pub per_rule: Vec<(String, usize)>,
}

impl Summary {
    pub fn rate(count: usize, time: Duration) -> String {
        if count == 0 { return "N/A".into(); }
        let secs = time.as_secs_f64().max(0.000_000_001);
        let rate = count as f64 / secs;
        let label = if rate >= 10000.0 { "Fantastic" }
            else if rate >= 5000.0 { "Excellent" }
            else if rate >= 1000.0 { "Good" }
            else if rate >= 100.0 { "Fair" }
            else { "Slow" };
        let formatted = format!("{rate:.2}");
        let (a, b) = formatted.split_once('.').unwrap_or((&formatted, "00"));
        let mut out = String::new();
        for (i, ch) in a.chars().enumerate() {
            if i > 0 && (a.len() - i) % 3 == 0 { out.push(','); }
            out.push(ch);
        }
        format!("{out}.{b} ({label})")
    }
}

#[derive(Debug, Clone, Default)]
pub struct RunResult {
    pub rows: Vec<ResultRow>,
    pub summary: Summary,
}

pub struct Prepared {
    pub regex: Regex,
    names: Vec<(usize, Vec<String>)>,
}

fn valid_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().map(|c| c.is_ascii_alphabetic() || c == '_').unwrap_or(false)
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

pub fn prepare(pattern: &str, ignore_case: bool, multiline: bool) -> Result<Prepared> {
    if pattern.trim().is_empty() { return Err(anyhow!("Enter a regular expression")); }
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut mapping: HashMap<String, Vec<String>> = HashMap::new();
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut stack: Vec<bool> = Vec::new();
    let mut in_class = false;
    let mut i = 0;

    let mut unique = |raw: &str, mapping: &mut HashMap<String, Vec<String>>| -> String {
        let base: String = raw.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
        let mut name = base.clone();
        let mut k = 1;
        while used.contains_key(&name) {
            name = format!("{base}__dup{k}");
            k += 1;
        }
        used.insert(name.clone(), 1);
        let mut names = Vec::new();
        for part in raw.split('.') {
            if !part.is_empty() && !names.iter().any(|n| n == part) {
                names.push(part.to_ascii_lowercase());
            }
        }
        mapping.insert(name.clone(), names);
        name
    };

    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            out.push(c);
            if i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
            } else { i += 1; }
            continue;
        }
        if in_class {
            out.push(c);
            if c == ']' { in_class = false; }
            i += 1;
            continue;
        }
        if c == '[' {
            in_class = true;
            out.push(c);
            i += 1;
            if i < chars.len() && chars[i] == '^' { out.push('^'); i += 1; }
            if i < chars.len() && chars[i] == ']' { out.push(']'); i += 1; }
            continue;
        }
        if c == '(' && chars.get(i + 1) == Some(&'?')
            && (chars.get(i + 2) == Some(&'<') || chars.get(i + 2) == Some(&'\''))
        {
            let quote = chars[i + 2] == '\'';
            let close = if quote { '\'' } else { '>' };
            let mut j = i + 3;
            while j < chars.len() && chars[j] != close { j += 1; }
            let raw: String = chars[i + 3..j.min(chars.len())].iter().collect();
            if j < chars.len() && valid_name(&raw) {
                let name = unique(&raw, &mut mapping);
                out.push_str(&format!("(?<{name}>"));
                if chars.get(j + 1) == Some(&')') {
                    out.push_str(default_regex_for(&raw));
                }
                stack.push(true);
                i = j + 1;
                continue;
            }
        }
        if c == '<' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '>' && (chars[j].is_ascii_alphanumeric() || chars[j] == '_' || chars[j] == '.') {
                j += 1;
            }
            if j < chars.len() && chars[j] == '>' && j > i + 1 {
                let raw: String = chars[i + 1..j].iter().collect();
                let known = raw.split('.').all(|p| {
                    let p = p.to_ascii_lowercase();
                    PARSE_TAGS.iter().any(|t| t.tag == p)
                        || crate::db::MAP_COLUMNS.iter().any(|c| crate::db::map_tag(c) == p)
                });
                if known {
                    let name = unique(&raw, &mut mapping);
                    out.push_str(&format!("(?<{name}>{})", default_regex_for(&raw)));
                    i = j + 1;
                    continue;
                }
            }
        }
        if c == '(' { stack.push(false); }
        if c == ')' { stack.pop(); }
        out.push(c);
        i += 1;
    }

    let mut flags = String::new();
    if ignore_case { flags.push('i'); }
    if multiline { flags.push('m'); }
    if !flags.is_empty() { out = format!("(?{flags}){out}"); }

    let regex = RegexBuilder::new(&out).backtrack_limit(1_000_000).build()
        .map_err(|e| anyhow!("Invalid regular expression: {e}"))?;
    let names = regex.capture_names().enumerate()
        .filter_map(|(i, n)| n.and_then(|n| mapping.get(n).map(|m| (i, m.clone()))))
        .collect();
    Ok(Prepared { regex, names })
}

#[derive(Clone)]
enum Condition {
    Any,
    Exact(String),
    NotExact(String),
    Regex(Regex),
    Literal(String),
}

fn condition(v: &str, ignore_case: bool) -> Condition {
    let v = v.trim();
    if v.is_empty() || v == "*" { return Condition::Any; }
    if let Some(rest) = v.strip_prefix("!=") { return Condition::NotExact(rest.to_string()); }
    if let Some(rest) = v.strip_prefix('=') { return Condition::Exact(rest.to_string()); }
    let p = if v.starts_with('<') && v.ends_with('>') && v.len() >= 2 {
        v[1..v.len() - 1].to_string()
    } else {
        v.to_string()
    };
    let p = if ignore_case { format!("(?i){p}") } else { p };
    match Regex::new(&p) {
        Ok(r) => Condition::Regex(r),
        Err(_) => Condition::Literal(v.to_string()),
    }
}

fn equal(a: &str, b: &str, ci: bool) -> bool {
    if ci { a.to_lowercase() == b.to_lowercase() } else { a == b }
}

struct CompiledSub {
    sub: DbSubRule,
    conditions: Vec<(String, Condition)>,
}

struct CompiledRule {
    rule: DbRule,
    prepared: std::result::Result<Prepared, String>,
    subs: Vec<CompiledSub>,
    regex: Arc<String>,
}

fn specific_vmid(s: &DbSubRule) -> bool {
    s.maps.get("vmid").map(|v| {
        let v = v.trim();
        !v.is_empty() && v != "*" && !v.starts_with("!=") && !v.starts_with('<')
    }).unwrap_or(false)
}

fn compile_rule(rule: DbRule, offline: bool) -> CompiledRule {
    let prepared = prepare(&rule.regex, rule.ignore_case, rule.multiline).map_err(|e| e.to_string());
    let mut subs: Vec<DbSubRule> = if offline { Vec::new() } else {
        rule.subrules.iter().filter(|s| s.status != RuleStatus::Development).cloned().collect()
    };
    subs.sort_by_key(|s| {
        let rank = match (specific_vmid(s), s.is_custom()) {
            (true, true) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (false, false) => 3,
        };
        (rank, s.sort_order)
    });
    let subs = subs.into_iter().map(|sub| {
        let conditions = sub.maps.iter().map(|(k, v)| (k.clone(), condition(v, rule.ignore_case))).collect();
        CompiledSub { sub, conditions }
    }).collect();
    let regex = Arc::new(rule.regex.clone());
    CompiledRule { rule, prepared, subs, regex }
}

#[derive(Default, Clone, Copy)]
struct Timing {
    regex: Duration,
    regex_matched: bool,
    regex_ran: bool,
}

fn evaluate(rules: &[CompiledRule], log: &ImportedLog, events: &HashMap<i32, String>, multi: bool) -> (ResultRow, Vec<Timing>) {
    let mut timings = Vec::new();
    let mut last = ResultRow { source_type: log.source_type.clone(), ..Default::default() };
    let mut timeout = false;
    let mut errors = Vec::new();

    for cr in rules {
        let prepared = match &cr.prepared {
            Ok(p) => p,
            Err(e) => {
                errors.push(format!("{}: {e}", cr.rule.name));
                continue;
            }
        };
        let t = Instant::now();
        let result = prepared.regex.captures(&log.message);
        let elapsed = t.elapsed();
        timings.push(Timing {
            regex: elapsed,
            regex_matched: matches!(&result, Ok(Some(_))),
            regex_ran: true,
        });
        match result {
            Ok(Some(caps)) => {
                let whole = caps.get(0).unwrap();
                let mut captures = Vec::new();
                let mut fields: BTreeMap<String, String> = BTreeMap::new();
                for (idx, names) in &prepared.names {
                    if let Some(m) = caps.get(*idx) {
                        for name in names {
                            captures.push(Capture {
                                name: name.clone(),
                                value: m.as_str().to_string(),
                                start: m.start(),
                                end: m.end(),
                            });
                            fields.entry(name.clone()).or_insert_with(|| m.as_str().to_string());
                        }
                    }
                }
                captures.sort_by_key(|c| (c.start, std::cmp::Reverse(c.end)));
                let ci = cr.rule.ignore_case;
                let sub = cr.subs.iter().find(|s| s.conditions.iter().all(|(k, cond)| {
                    let actual = fields.get(k);
                    match cond {
                        Condition::Any => true,
                        Condition::Exact(v) => actual.map(|a| equal(a, v, ci)).unwrap_or(false),
                        Condition::NotExact(v) => actual.map(|a| !equal(a, v, ci)).unwrap_or(true),
                        Condition::Regex(r) => actual.map(|a| r.is_match(a).unwrap_or(false)).unwrap_or(false),
                        Condition::Literal(v) => actual.map(|a| equal(a, v, ci)).unwrap_or(false),
                    }
                }));
                let pattern = cr.rule.name.to_ascii_lowercase().starts_with("pattern");
                let mut row = ResultRow {
                    matched: true,
                    matched_rule: cr.rule.name.clone(),
                    base_rule: cr.rule.name.clone(),
                    base_rule_id: cr.rule.id,
                    source_type: log.source_type.clone(),
                    start: Some(whole.start()),
                    end: Some(whole.end()),
                    captures,
                    regex: cr.regex.clone(),
                    ..Default::default()
                };
                let mut event = cr.rule.common_event_id;
                if let Some(s) = sub {
                    row.matched_rule = s.sub.name.clone();
                    row.subrule_id = s.sub.id;
                    event = s.sub.common_event_id.or(event);
                } else if pattern {
                    row.matched = false;
                    row.matched_rule.clear();
                    row.error = Some("The base pattern matched, but no sub-rule classified the log.".into());
                    event = None;
                }
                row.common_event = event.and_then(|e| events.get(&e).cloned()).unwrap_or_default();
                if row.matched || !multi {
                    return (row, timings);
                }
                last = row;
            }
            Ok(None) => {}
            Err(e) => {
                let msg = e.to_string();
                if msg.to_ascii_lowercase().contains("backtrack") {
                    timeout = true;
                }
                errors.push(format!("{}: {msg}", cr.rule.name));
            }
        }
    }
    if timeout { last.timed_out = true; }
    if !errors.is_empty() {
        last.error = Some(errors.join("\n"));
    }
    (last, timings)
}

pub struct Job {
    pub rules: Vec<DbRule>,
    pub logs: Arc<Vec<ImportedLog>>,
    pub events: Arc<HashMap<i32, String>>,
    pub timeout_ms: u64,
    pub multi: bool,
    pub offline: bool,
    pub cancel: Arc<AtomicBool>,
    pub progress: Arc<AtomicUsize>,
}

pub fn run(job: Job) -> Result<RunResult> {
    let started = Instant::now();
    if job.rules.is_empty() { return Err(anyhow!("There are no rules to test")); }
    if !job.multi {
        let r = &job.rules[0];
        prepare(&r.regex, r.ignore_case, r.multiline)?;
    }
    let rules = Arc::new(job.rules.into_iter().map(|r| compile_rule(r, job.offline)).collect::<Vec<_>>());
    let mut out = RunResult::default();
    let mut next = 0usize;
    let timeout = Duration::from_millis(job.timeout_ms.max(1));

    while next < job.logs.len() {
        if job.cancel.load(Ordering::Relaxed) {
            out.summary.cancelled = true;
            break;
        }
        let (tx, rx) = mpsc::sync_channel(256);
        let wr = rules.clone();
        let logs = job.logs.clone();
        let events = job.events.clone();
        let cancel = job.cancel.clone();
        let abandoned = Arc::new(AtomicBool::new(false));
        let wa = abandoned.clone();
        let start_index = next;
        let multi = job.multi;
        std::thread::spawn(move || {
            for i in start_index..logs.len() {
                if cancel.load(Ordering::Relaxed) || wa.load(Ordering::Relaxed) { break; }
                let t = Instant::now();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    evaluate(&wr, &logs[i], &events, multi)
                }));
                let (row, timing) = result.unwrap_or_else(|_| {
                    (ResultRow { error: Some("The parser stopped unexpectedly on this log.".into()), ..Default::default() }, Vec::new())
                });
                if tx.send((i, row, timing, t.elapsed())).is_err() { break; }
            }
        });

        loop {
            if job.cancel.load(Ordering::Relaxed) {
                abandoned.store(true, Ordering::Relaxed);
                out.summary.cancelled = true;
                break;
            }
            // Allow a little scheduling overhead for very small configured timeouts.
            match rx.recv_timeout(timeout) {
                Ok((i, row, timings, elapsed)) => {
                    let s = &mut out.summary;
                    s.processed += 1;
                    if row.timed_out { s.timed_out += 1; }
                    else if row.matched { s.matched += 1; }
                    else { s.unmatched += 1; }
                    if row.error.is_some() && !row.timed_out { s.errors += 1; }
                    for t in timings {
                        if t.regex_ran {
                            let k = if t.regex_matched { 1 } else { 2 };
                            s.regex_time[0] += t.regex;
                            s.regex_time[k] += t.regex;
                            s.regex_counts[0] += 1;
                            s.regex_counts[k] += 1;
                        }
                    }
                    s.rule_time[0] += elapsed;
                    if row.matched { s.rule_time[1] += elapsed; }
                    else if !row.timed_out { s.rule_time[2] += elapsed; }
                    out.rows.push(row);
                    next = i + 1;
                    job.progress.store(next, Ordering::Relaxed);
                    if next >= job.logs.len() { break; }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    abandoned.store(true, Ordering::Relaxed);
                    out.summary.processed += 1;
                    out.summary.timed_out += 1;
                    out.summary.rule_time[0] += timeout;
                    out.rows.push(ResultRow {
                        timed_out: true,
                        source_type: job.logs[next].source_type.clone(),
                        error: Some(format!("Rule evaluation timed out after {} ms", job.timeout_ms)),
                        ..Default::default()
                    });
                    next += 1;
                    job.progress.store(next, Ordering::Relaxed);
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if job.cancel.load(Ordering::Relaxed) {
                        out.summary.cancelled = true;
                        break;
                    }
                    return Err(anyhow!("The test worker stopped unexpectedly"));
                }
            }
        }
        if out.summary.cancelled { break; }
    }

    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for r in &out.rows {
        if r.matched {
            let key = if r.base_rule == r.matched_rule || r.base_rule.is_empty() {
                r.matched_rule.clone()
            } else {
                format!("{} / {}", r.base_rule, r.matched_rule)
            };
            if let Some(&i) = index.get(&key) { counts[i].1 += 1; }
            else {
                index.insert(key.clone(), counts.len());
                counts.push((key, 1));
            }
        }
    }
    out.summary.per_rule = counts;
    out.summary.total_time = started.elapsed();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{SAMPLE_LOG, SAMPLE_REGEX};

    fn run_one(pattern: &str, logs: &[&str]) -> RunResult {
        run(Job {
            rules: vec![DbRule { regex: pattern.into(), name: "Offline".into(), ..Default::default() }],
            logs: Arc::new(logs.iter().map(|s| ImportedLog { message: (*s).into(), ..Default::default() }).collect()),
            events: Arc::new(HashMap::new()),
            timeout_ms: 1000,
            multi: false,
            offline: true,
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(AtomicUsize::new(0)),
        }).unwrap()
    }

    #[test]
    fn captures_tags_and_repeated_groups() {
        let r = run_one(r"<sip>\s+(?<tag1.login>\w+)|(?<tag1>\d+)", &["10.0.0.1 alice", "none"]);
        assert!(r.rows[0].matched);
        assert_eq!(r.rows[0].field("sip"), "10.0.0.1");
        assert_eq!(r.rows[0].field("login"), "alice");
        assert_eq!(r.rows[0].field("tag1"), "alice");
        assert_eq!(r.summary.matched, 1);
        assert_eq!(r.summary.unmatched, 1);
    }

    #[test]
    fn supports_lookaround_and_case() {
        let r = run_one(r"(?<=user=)(?<login>\w+)", &["USER=Bob"]);
        assert!(r.rows[0].matched);
        assert_eq!(r.rows[0].field("login"), "Bob");
    }

    #[test]
    fn parses_sample_sql_log() {
        let r = run_one(SAMPLE_REGEX, &[SAMPLE_LOG]);
        assert!(r.rows[0].matched, "{:?}", r.rows[0].error);
        assert_eq!(r.rows[0].field("dname"), "DBSERVER");
        assert_eq!(r.rows[0].field("tag1"), "18453");
        assert_eq!(r.rows[0].field("login"), "NT AUTHORITY\\SYSTEM");
    }

    #[test]
    fn subrule_classifies_matching_field() {
        let mut maps = std::collections::BTreeMap::new();
        maps.insert("tag1".into(), "18453".into());
        let rule = DbRule {
            name: "SQL Auth".into(),
            regex: SAMPLE_REGEX.into(),
            common_event_id: Some(1),
            subrules: vec![DbSubRule {
                id: Some(1000000002),
                name: "Login success".into(),
                common_event_id: Some(2),
                status: RuleStatus::Production,
                sort_order: 10,
                maps,
            }],
            ..Default::default()
        };
        let mut events = HashMap::new();
        events.insert(2, "Authentication Success".into());
        let result = run(Job {
            rules: vec![rule],
            logs: Arc::new(vec![ImportedLog { message: SAMPLE_LOG.into(), ..Default::default() }]),
            events: Arc::new(events),
            timeout_ms: 1000,
            multi: false,
            offline: false,
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(AtomicUsize::new(0)),
        }).unwrap();
        assert!(result.rows[0].matched);
        assert_eq!(result.rows[0].matched_rule, "Login success");
        assert_eq!(result.rows[0].common_event, "Authentication Success");
    }
}
