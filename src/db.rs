use crate::emdb::EmdbClient;
use crate::model::{CommonEvent, LogSourceType, RuleStatus};
use anyhow::{anyhow, bail, Result};
use std::collections::{BTreeMap, HashMap};

pub const CUSTOM_ID: i32 = 1_000_000_000;
pub const MAP_COLUMNS: &[&str] = &["MapTag1", "MapTag2", "MapTag3", "MapTag4", "MapTag5", "MapTag6", "MapTag7", "MapTag8", "MapTag9", "MapTag10", "MapVMID", "MapSIP", "MapDIP", "MapSName", "MapDName", "MapSPort", "MapDPort", "MapProtocolID", "MapLogin", "MapAccount", "MapGroup", "MapDomain", "MapSession", "MapProcess", "MapObject", "MapURL", "MapSender", "MapRecipient", "MapSubject", "MapBytesIn", "MapBytesOut", "MapItemsIn", "MapItemsOut", "MapDuration", "MapAmount", "MapQuantity", "MapRate", "MapSize", "MapUCF_A", "MapUCF_B", "MapUCF_C", "MapUCF_D", "MapUCF_E", "MapUCF_F", "MapUCF_G", "MapUCF_H", "MapUCF_I", "MapUCF_J", "MapUC50_A", "MapUC50_B", "MapUC50_C", "MapUC50_D", "MapUC50_E", "MapUC50_F", "MapUC50_G", "MapUC50_H", "MapUC50_I", "MapUC50_J", "MapUC100_A", "MapUC100_B", "MapUC100_C", "MapUC100_D", "MapUC100_E", "MapUC100_F", "MapUC100_G", "MapUC100_H", "MapUC100_I", "MapUC100_J", "MapUC255_A", "MapUC255_B", "MapUC255_C", "MapUC255_D", "MapUC255_E", "MapUC1000_A", "MapUC1000_B", "MapUC1000_C", "MapUC1000_D", "MapUC1000_E", "MapSMAC", "MapDMAC", "MapSNATIP", "MapDNATIP", "MapSInterface", "MapDInterface", "MapPID", "MapSeverity", "MapVersion", "MapCommand", "MapObjectName", "MapSNATPort", "MapDNATPort", "MapDomainOrigin", "MapHash", "MapPolicy", "MapVendorInfo", "MapResult", "MapObjectType", "MapCVE", "MapUserAgent", "MapParentProcessId", "MapParentProcessName", "MapParentProcessPath", "MapSerialNumber", "MapReason", "MapStatus", "MapThreatId", "MapThreatName", "MapSessionType", "MapAction", "MapResponseCode"];

pub fn map_tag(column: &str) -> String {
    let t = column.get(3..).unwrap_or(column).to_ascii_lowercase();
    match t.as_str() {
        "protocolid" => "protnum".into(),
        "pid" => "processid".into(),
        _ => t,
    }
}

pub fn status_code(s: RuleStatus) -> i32 {
    match s {
        RuleStatus::Production => 1,
        RuleStatus::Test => 2,
        RuleStatus::Development => 3,
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DbSubRule {
    pub id: Option<i32>,
    pub name: String,
    pub common_event_id: Option<i32>,
    pub status: RuleStatus,
    pub sort_order: i32,
    pub maps: BTreeMap<String, String>,
}

impl DbSubRule {
    pub fn is_custom(&self) -> bool {
        self.id.map(|i| i >= CUSTOM_ID).unwrap_or(true)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DbRule {
    pub id: Option<i32>,
    pub regex_id: Option<i32>,
    pub name: String,
    pub common_event_id: Option<i32>,
    pub status: RuleStatus,
    pub description: String,
    pub regex: String,
    pub ignore_case: bool,
    pub multiline: bool,
    pub sources: Vec<i32>,
    pub subrules: Vec<DbSubRule>,
}

impl Default for DbRule {
    fn default() -> Self {
        Self {
            id: None,
            regex_id: None,
            name: String::new(),
            common_event_id: None,
            status: RuleStatus::Development,
            description: String::new(),
            regex: String::new(),
            ignore_case: true,
            multiline: false,
            sources: Vec::new(),
            subrules: Vec::new(),
        }
    }
}

impl DbRule {
    pub fn is_custom(&self) -> bool {
        self.id.map(|i| i >= CUSTOM_ID).unwrap_or(true)
    }

    pub fn clone_as_custom(&self) -> Self {
        let mut c = self.clone();
        c.id = None;
        c.regex_id = None;
        let base: String = c.name.chars().take(43).collect();
        c.name = format!("{base} Custom");
        c.status = RuleStatus::Development;
        for s in &mut c.subrules {
            s.id = None;
        }
        c
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrowserRule {
    pub id: i32,
    pub regex_id: i32,
    pub name: String,
    pub regex: String,
    pub sort_order: i32,
    pub sort_above: String,
    pub auto_sort: bool,
    pub status: RuleStatus,
}

impl BrowserRule {
    pub fn is_custom(&self) -> bool { self.id >= CUSTOM_ID }
}

#[derive(Debug, Clone, Default)]
pub struct DbInfo {
    pub sources: Vec<LogSourceType>,
    pub events: Vec<CommonEvent>,
}

type Row = Vec<Option<String>>;

fn s(r: &Row, i: usize) -> String {
    r.get(i).and_then(|v| v.clone()).unwrap_or_default()
}
fn n(r: &Row, i: usize) -> i32 {
    s(r, i).parse().unwrap_or(0)
}
fn opt(r: &Row, i: usize) -> Option<i32> {
    r.get(i).and_then(|v| v.as_ref()).and_then(|v| v.parse().ok())
}

fn lit(value: &str) -> Result<String> {
    if value.contains('\0') { bail!("Text cannot contain a null character"); }
    Ok(format!("N'{}'", value.replace('\'', "''")))
}

fn decode_sort_above(hex: &str) -> String {
    if hex.is_empty() { return String::new(); }
    let bytes: Option<Vec<u8>> = (0..hex.len())
        .step_by(2)
        .map(|i| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
        .collect();
    if let Some(b) = bytes {
        if b.len() >= 8 && b.len() % 4 == 0 {
            let ints: Vec<i32> = b.chunks(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            if ints[0] == 1 && ints[1] >= 0 && ints[1] as usize == ints.len() - 2 {
                return ints[2..].iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
            }
        }
    }
    format!("0x{hex}")
}

pub async fn info(c: &mut EmdbClient) -> Result<DbInfo> {
    let rows = c.v2_query(
        "SELECT MsgSourceTypeID, Name FROM dbo.MsgSourceType
         WHERE RecordStatus=1 AND MsgSourceTypeID > -1000001
         AND (IsMST=1 OR (IsMST=2 AND MsgSourceFormat<>0))
         AND MsgSourceTypeID NOT IN (-1000000,1000695)
         ORDER BY Name"
    ).await?;
    let sources = rows.iter().map(|r| LogSourceType {
        id: n(r, 0),
        name: s(r, 1),
        is_system: n(r, 0) < CUSTOM_ID,
    }).collect();
    let events = c.v2_query("SELECT CommonEventID, Name FROM dbo.CommonEvent WHERE RecordStatus=1 ORDER BY Name")
        .await?.iter().map(|r| CommonEvent { id: n(r, 0), name: s(r, 1) }).collect();
    Ok(DbInfo { sources, events })
}

pub async fn browser(c: &mut EmdbClient, source: i32) -> Result<Vec<BrowserRule>> {
    let sql = format!(
        "SELECT r.MPERuleID,r.MPERuleRegexID,r.Name,x.RegexTagged,a.SortOrder,
                COALESCE(a.CustomSortAbove,a.SortAbove),a.AutoSort,r.RuleStatus
         FROM dbo.MPERuleToMsgSourceType a
         JOIN dbo.MPERule r ON r.MPERuleRegexID=a.MPERuleRegexID AND r.BaseRule=1
         JOIN dbo.MPERuleRegex x ON x.MPERuleRegexID=r.MPERuleRegexID
         WHERE a.MsgSourceTypeID={source} AND r.RecordStatus=1 AND x.RecordStatus=1
         ORDER BY a.SortOrder,r.MPERuleID"
    );
    Ok(c.v2_query(&sql).await?.iter().map(|r| BrowserRule {
        id: n(r, 0),
        regex_id: n(r, 1),
        name: s(r, 2),
        regex: s(r, 3),
        sort_order: n(r, 4),
        sort_above: decode_sort_above(&s(r, 5)),
        auto_sort: n(r, 6) != 0,
        status: RuleStatus::from_db(n(r, 7)),
    }).collect())
}

async fn load_where(c: &mut EmdbClient, condition: &str) -> Result<Vec<DbRule>> {
    let rows = c.v2_query(&format!(
        "SELECT r.MPERuleID,r.MPERuleRegexID,r.Name,r.CommonEventID,r.RuleStatus,r.ShortDesc,
                x.RegexTagged,x.IgnoreCase,x.Multiline
         FROM dbo.MPERule r JOIN dbo.MPERuleRegex x ON x.MPERuleRegexID=r.MPERuleRegexID
         WHERE r.BaseRule=1 AND r.RecordStatus=1 AND ({condition})
         ORDER BY r.MPERuleID"
    )).await?;
    let mut rules: Vec<DbRule> = rows.iter().map(|r| DbRule {
        id: Some(n(r, 0)),
        regex_id: Some(n(r, 1)),
        name: s(r, 2),
        common_event_id: opt(r, 3),
        status: RuleStatus::from_db(n(r, 4)),
        description: s(r, 5),
        regex: s(r, 6),
        ignore_case: n(r, 7) != 0,
        multiline: n(r, 8) != 0,
        sources: Vec::new(),
        subrules: Vec::new(),
    }).collect();
    if rules.is_empty() { return Ok(rules); }

    let assoc = c.v2_query(&format!(
        "SELECT DISTINCT a.MPERuleRegexID,a.MsgSourceTypeID
         FROM dbo.MPERuleToMsgSourceType a
         JOIN dbo.MPERule r ON r.MPERuleRegexID=a.MPERuleRegexID
         WHERE r.BaseRule=1 AND r.RecordStatus=1 AND ({condition})
         ORDER BY a.MPERuleRegexID,a.MsgSourceTypeID"
    )).await?;
    let mut amap: HashMap<i32, Vec<i32>> = HashMap::new();
    for r in assoc { amap.entry(n(&r, 0)).or_default().push(n(&r, 1)); }

    let maps = MAP_COLUMNS.iter().map(|m| format!("sub.[{m}]")).collect::<Vec<_>>().join(",");
    let subs = c.v2_query(&format!(
        "SELECT sub.MPERuleRegexID,sub.MPERuleID,sub.Name,sub.CommonEventID,sub.RuleStatus,sub.SortOrder,{maps}
         FROM dbo.MPERule sub
         WHERE sub.BaseRule=0 AND sub.RecordStatus=1 AND sub.MPERuleRegexID IN
           (SELECT r.MPERuleRegexID FROM dbo.MPERule r WHERE r.BaseRule=1 AND r.RecordStatus=1 AND ({condition}))
         ORDER BY sub.SortOrder,sub.MPERuleID"
    )).await?;
    let mut smap: HashMap<i32, Vec<DbSubRule>> = HashMap::new();
    for r in subs {
        let mut m = BTreeMap::new();
        for (i, col) in MAP_COLUMNS.iter().enumerate() {
            if let Some(Some(v)) = r.get(6 + i) {
                if !v.is_empty() { m.insert(map_tag(col), v.clone()); }
            }
        }
        smap.entry(n(&r, 0)).or_default().push(DbSubRule {
            id: Some(n(&r, 1)),
            name: s(&r, 2),
            common_event_id: opt(&r, 3),
            status: RuleStatus::from_db(n(&r, 4)),
            sort_order: n(&r, 5),
            maps: m,
        });
    }
    for r in &mut rules {
        let id = r.regex_id.unwrap();
        r.sources = amap.get(&id).cloned().unwrap_or_default();
        r.subrules = smap.get(&id).cloned().unwrap_or_default();
    }
    Ok(rules)
}

pub async fn load(c: &mut EmdbClient, id: i32) -> Result<DbRule> {
    load_where(c, &format!("r.MPERuleID={id}")).await?
        .into_iter().next().ok_or_else(|| anyhow!("Rule {id} was not found or is inactive"))
}

pub async fn load_source(c: &mut EmdbClient, source: i32) -> Result<Vec<DbRule>> {
    let order = browser(c, source).await?;
    let rules = load_where(c, &format!(
        "EXISTS (SELECT 1 FROM dbo.MPERuleToMsgSourceType sa WHERE sa.MPERuleRegexID=r.MPERuleRegexID AND sa.MsgSourceTypeID={source})"
    )).await?;
    let mut map: HashMap<i32, DbRule> = rules.into_iter().filter_map(|r| r.id.map(|id| (id, r))).collect();
    let mut out: Vec<DbRule> = order.iter().filter_map(|b| map.remove(&b.id)).collect();
    // LogRhythm evaluates custom base rules before system base rules.
    out.sort_by_key(|r| if r.is_custom() { 0 } else { 1 });
    Ok(out)
}

fn check_len(label: &str, value: &str, max: usize, required: bool) -> Result<()> {
    if required && value.trim().is_empty() { bail!("{label} is required"); }
    if value.chars().count() > max { bail!("{label} cannot exceed {max} characters"); }
    Ok(())
}

pub fn validate(rule: &DbRule) -> Result<()> {
    check_len("Rule name", &rule.name, 50, true)?;
    check_len("Regular expression", &rule.regex, 6000, true)?;
    check_len("Brief description", &rule.description, 1000, false)?;
    if rule.common_event_id.is_none() { bail!("Select a Common Event"); }
    if rule.sources.is_empty() { bail!("Select at least one log source type"); }
    for sub in &rule.subrules {
        check_len("Sub-rule name", &sub.name, 50, true)?;
        if sub.common_event_id.is_none() { bail!("Select a Common Event for sub-rule {}", sub.name); }
        for (k, v) in &sub.maps {
            check_len(&format!("Sub-rule field {k}"), v, 1000, false)?;
            if !MAP_COLUMNS.iter().any(|c| map_tag(c) == *k) {
                bail!("Unknown sub-rule field {k}");
            }
        }
    }
    Ok(())
}

fn map_value(sub: &DbSubRule, col: &str) -> Result<String> {
    match sub.maps.get(&map_tag(col)) {
        Some(v) if !v.is_empty() => lit(v),
        _ => Ok("NULL".into()),
    }
}

fn insert_rule(sql: &mut String, name: &str, event: i32, status: RuleStatus, desc: &str,
               base: bool, sort: i32, sub: Option<&DbSubRule>) -> Result<()> {
    let mut cols = vec![
        "MPERuleID".to_string(), "MPERuleRegexID".into(), "CommonEventID".into(),
        "Name".into(), "FullName".into(), "BaseRule".into(), "ShortDesc".into(),
        "DefMsgTTL".into(), "DefMsgArchiveMode".into(), "DefForwarding".into(),
        "InheritTech".into(), "RecordStatus".into(), "SortOrder".into(), "RuleStatus".into(),
    ];
    let mut vals = vec![
        "@new".to_string(), "@regex".into(), event.to_string(),
        lit(name)?, lit(name)?, if base { "1".into() } else { "0".into() }, lit(desc)?,
        "32".into(), "2".into(), "0".into(), "1".into(), "1".into(), sort.to_string(),
        status_code(status).to_string(),
    ];
    if let Some(sub) = sub {
        for col in MAP_COLUMNS {
            if sub.maps.contains_key(&map_tag(col)) {
                cols.push(format!("[{col}]"));
                vals.push(map_value(sub, col)?);
            }
        }
    }
    sql.push_str(&format!(
        "SET @new=ISNULL((SELECT MAX(MPERuleID)+1 FROM dbo.MPERule WITH (TABLOCKX,HOLDLOCK) WHERE MPERuleID>=1000000000),1000000001);\n\
         INSERT dbo.MPERule ({}) VALUES ({});\n",
        cols.join(","), vals.join(",")
    ));
    Ok(())
}

pub fn save_sql(rule: &DbRule, original: Option<&DbRule>) -> Result<String> {
    validate(rule)?;
    if !rule.is_custom() { bail!("System rules are read-only. Clone this rule to save a custom copy."); }
    let mut sql = String::from(
        "SET NOCOUNT ON; SET XACT_ABORT ON;\nBEGIN TRY\nBEGIN TRANSACTION;\n\
         DECLARE @rule int, @regex int, @new int, @lock int;\n\
         EXEC @lock=sp_getapplock @Resource='mpe-studio-save',@LockMode='Exclusive',@LockOwner='Transaction',@LockTimeout=10000;\n\
         IF @lock<0 THROW 50000,'Another save is in progress. Try again.',1;\n"
    );
    let mut events = vec![rule.common_event_id.unwrap()];
    events.extend(rule.subrules.iter().filter_map(|s| s.common_event_id));
    events.sort_unstable();
    events.dedup();
    for e in events {
        // Existing inactive events may remain on unchanged sub-rules.
        let unchanged = original.map(|o| {
            o.common_event_id == Some(e) || o.subrules.iter().any(|s| s.common_event_id == Some(e))
        }).unwrap_or(false);
        if !unchanged {
            sql.push_str(&format!(
                "IF NOT EXISTS(SELECT 1 FROM dbo.CommonEvent WHERE CommonEventID={e} AND RecordStatus=1) THROW 50000,'The selected Common Event is not active.',1;\n"
            ));
        }
    }

    if let Some(id) = rule.id {
        let old = original.ok_or_else(|| anyhow!("The original rule is missing. Reload the rule."))?;
        if old.id != Some(id) { bail!("The loaded rule does not match the rule being saved."); }
        let rid = rule.regex_id.ok_or_else(|| anyhow!("The rule has no regex ID."))?;
        sql.push_str(&format!(
            "SET @rule={id}; SET @regex={rid};\n\
             IF NOT EXISTS(SELECT 1 FROM dbo.MPERule WITH (UPDLOCK,HOLDLOCK) WHERE MPERuleID=@rule AND MPERuleRegexID=@regex AND BaseRule=1 AND RecordStatus=1 AND MPERuleID>=1000000000) THROW 50000,'The custom rule no longer exists.',1;\n"
        ));
        // Reject stale edits using the original content.
        sql.push_str(&format!(
            "IF NOT EXISTS(SELECT 1 FROM dbo.MPERule r JOIN dbo.MPERuleRegex x WITH (UPDLOCK,HOLDLOCK) ON x.MPERuleRegexID=r.MPERuleRegexID
             WHERE r.MPERuleID=@rule AND r.Name={} AND r.CommonEventID={} AND r.RuleStatus={}
             AND ISNULL(r.ShortDesc,'')={} AND x.RegexTagged={} AND x.IgnoreCase={} AND x.Multiline={})
             THROW 50000,'This rule changed in the database. Reload it before saving.',1;\n",
            lit(&old.name)?, old.common_event_id.unwrap_or(0), status_code(old.status),
            lit(&old.description)?, lit(&old.regex)?, old.ignore_case as i32, old.multiline as i32
        ));
        sql.push_str(&format!(
            "IF (SELECT COUNT(*) FROM dbo.MPERuleToMsgSourceType WITH (UPDLOCK,HOLDLOCK) WHERE MPERuleRegexID=@regex)<>{} THROW 50000,'The log source associations changed. Reload the rule before saving.',1;\n",
            old.sources.len()
        ));
        for src in &old.sources {
            sql.push_str(&format!(
                "IF NOT EXISTS(SELECT 1 FROM dbo.MPERuleToMsgSourceType WHERE MPERuleRegexID=@regex AND MsgSourceTypeID={src}) THROW 50000,'The log source associations changed. Reload the rule before saving.',1;\n"
            ));
        }
        let full = if old.name != rule.name {
            format!(",FullName=CASE WHEN FullName=Name THEN {} ELSE FullName END", lit(&rule.name)?)
        } else { String::new() };
        sql.push_str(&format!(
            "UPDATE dbo.MPERule SET Name={},CommonEventID={},RuleStatus={},ShortDesc={}{} WHERE MPERuleID=@rule;\n",
            lit(&rule.name)?, rule.common_event_id.unwrap(), status_code(rule.status), lit(&rule.description)?, full
        ));
        if old.regex != rule.regex || old.ignore_case != rule.ignore_case || old.multiline != rule.multiline {
            sql.push_str(&format!(
                "IF EXISTS(SELECT 1 FROM dbo.MPERule WHERE MPERuleRegexID=@regex AND BaseRule=1 AND RecordStatus=1 AND MPERuleID<>@rule) THROW 50000,'This regular expression is shared by another base rule. Clone the rule to save changes.',1;\n\
                 UPDATE dbo.MPERuleRegex SET RegexTagged={},IgnoreCase={},Multiline={} WHERE MPERuleRegexID=@regex;\n",
                lit(&rule.regex)?, rule.ignore_case as i32, rule.multiline as i32
            ));
        }
    } else {
        sql.push_str(&format!(
            "SET @regex=ISNULL((SELECT MAX(MPERuleRegexID)+1 FROM dbo.MPERuleRegex WITH (TABLOCKX,HOLDLOCK) WHERE MPERuleRegexID>=1000000000),1000000001);\n\
             INSERT dbo.MPERuleRegex (MPERuleRegexID,RegexTagged,IgnoreCase,Multiline,RecordStatus,PerfMonMode,VersionMajor,VersionMinor)
             VALUES (@regex,{},{},{},1,1,0,0);\n",
            lit(&rule.regex)?, rule.ignore_case as i32, rule.multiline as i32
        ));
        insert_rule(&mut sql, &rule.name, rule.common_event_id.unwrap(), rule.status, &rule.description, true, 1, None)?;
        sql.push_str("SET @rule=@new;\n");
    }

    if let Some(old) = original.filter(|_| rule.id.is_some()) {
        for src in &old.sources {
            if !rule.sources.contains(src) {
                sql.push_str(&format!(
                    "DELETE dbo.MPERuleToMsgSourceType WHERE MPERuleRegexID=@regex AND MsgSourceTypeID={src};\n"
                ));
            }
        }
    }
    for src in &rule.sources {
        sql.push_str(&format!(
            "IF NOT EXISTS(SELECT 1 FROM dbo.MsgSourceType WHERE MsgSourceTypeID={src} AND RecordStatus=1) THROW 50000,'A selected log source type is not active.',1;\n\
             IF NOT EXISTS(SELECT 1 FROM dbo.MPERuleToMsgSourceType WHERE MPERuleRegexID=@regex AND MsgSourceTypeID={src})
             INSERT dbo.MPERuleToMsgSourceType(MsgSourceTypeID,MPERuleRegexID,SortOrder)
             SELECT {src},@regex,ISNULL(MAX(SortOrder),0)+1 FROM dbo.MPERuleToMsgSourceType WITH (UPDLOCK,HOLDLOCK) WHERE MsgSourceTypeID={src};\n"
        ));
    }

    if let Some(old) = original.filter(|_| rule.id.is_some()) {
        sql.push_str(&format!(
            "IF (SELECT COUNT(*) FROM dbo.MPERule WITH (UPDLOCK,HOLDLOCK) WHERE MPERuleRegexID=@regex AND BaseRule=0 AND RecordStatus=1)<>{} THROW 50000,'The sub-rules changed in the database. Reload the rule before saving.',1;\n",
            old.subrules.len()
        ));
        for sub in &old.subrules {
            let id = sub.id.unwrap();
            let mut checks = vec![
                format!("MPERuleID={id}"),
                "MPERuleRegexID=@regex".into(),
                "BaseRule=0".into(),
                "RecordStatus=1".into(),
                format!("Name={}", lit(&sub.name)?),
                format!("CommonEventID={}", sub.common_event_id.unwrap_or(0)),
                format!("RuleStatus={}", status_code(sub.status)),
                format!("SortOrder={}", sub.sort_order),
            ];
            for col in MAP_COLUMNS {
                let v = sub.maps.get(&map_tag(col)).map(String::as_str).unwrap_or("");
                checks.push(format!("ISNULL([{col}],'')={}", lit(v)?));
            }
            sql.push_str(&format!(
                "IF NOT EXISTS(SELECT 1 FROM dbo.MPERule WHERE {}) THROW 50000,'A sub-rule changed in the database. Reload the rule before saving.',1;\n",
                checks.join(" AND ")
            ));
            match rule.subrules.iter().find(|s| s.id == Some(id)) {
                None => {
                    if !sub.is_custom() { bail!("System sub-rules cannot be removed."); }
                    sql.push_str(&format!("UPDATE dbo.MPERule SET RecordStatus=0 WHERE MPERuleID={id};\n"));
                }
                Some(current) if current != sub => {
                    if !sub.is_custom() { bail!("System sub-rules are read-only."); }
                    let mut sets = vec![
                        format!("Name={}", lit(&current.name)?),
                        format!("FullName={}", lit(&current.name)?),
                        format!("CommonEventID={}", current.common_event_id.unwrap()),
                        format!("RuleStatus={}", status_code(current.status)),
                        format!("SortOrder={}", current.sort_order),
                    ];
                    for col in MAP_COLUMNS {
                        let tag = map_tag(col);
                        if current.maps.get(&tag) != sub.maps.get(&tag) {
                            sets.push(format!("[{col}]={}", map_value(current, col)?));
                        }
                    }
                    sql.push_str(&format!("UPDATE dbo.MPERule SET {} WHERE MPERuleID={id};\n", sets.join(",")));
                }
                _ => {}
            }
        }
    }
    for sub in &rule.subrules {
        if let Some(id) = sub.id {
            if !original.map(|o| o.subrules.iter().any(|s| s.id == Some(id))).unwrap_or(false) || rule.id.is_none() {
                bail!("Unexpected sub-rule ID {id}");
            }
        } else {
            insert_rule(&mut sql, &sub.name, sub.common_event_id.unwrap(), sub.status, "", false, sub.sort_order, Some(sub))?;
        }
    }
    sql.push_str(
        "COMMIT TRANSACTION;\nSELECT @rule;\nEND TRY\nBEGIN CATCH\n\
         IF @@TRANCOUNT>0 ROLLBACK TRANSACTION;\nTHROW;\nEND CATCH;\n"
    );
    Ok(sql)
}

pub async fn save(c: &mut EmdbClient, rule: &DbRule, original: Option<&DbRule>) -> Result<DbRule> {
    let sql = save_sql(rule, original)?;
    let rows = c.v2_query(&sql).await?;
    let id = rows.first().and_then(|r| opt(r, 0)).ok_or_else(|| anyhow!("The database did not return the saved rule ID"))?;
    load(c, id).await
}

pub fn order_sql(source: i32, original: &[BrowserRule], changed: &[BrowserRule]) -> Result<String> {
    if original.len() != changed.len() { bail!("The rule list changed. Reload it before saving the order."); }
    let mut a: Vec<i32> = original.iter().map(|r| r.id).collect();
    let mut b: Vec<i32> = changed.iter().map(|r| r.id).collect();
    a.sort_unstable(); b.sort_unstable();
    if a != b { bail!("The rule list changed. Reload it before saving the order."); }
    let mut sql = String::from("SET NOCOUNT ON; SET XACT_ABORT ON;\nBEGIN TRY\nBEGIN TRANSACTION;\n");
    sql.push_str(&format!(
        "IF (SELECT COUNT(*) FROM dbo.MPERuleToMsgSourceType a WITH (UPDLOCK,HOLDLOCK)
         JOIN dbo.MPERule r ON r.MPERuleRegexID=a.MPERuleRegexID AND r.BaseRule=1 AND r.RecordStatus=1
         JOIN dbo.MPERuleRegex x ON x.MPERuleRegexID=r.MPERuleRegexID AND x.RecordStatus=1
         WHERE a.MsgSourceTypeID={source})<>{} THROW 50000,'The rule list changed. Reload it before saving the order.',1;\n",
        original.len()
    ));
    for r in original {
        sql.push_str(&format!(
            "IF NOT EXISTS(SELECT 1 FROM dbo.MPERuleToMsgSourceType WHERE MsgSourceTypeID={source} AND MPERuleRegexID={} AND SortOrder={}) THROW 50000,'The rule order changed. Reload it before saving.',1;\n",
            r.regex_id, r.sort_order
        ));
    }
    for (i, r) in changed.iter().enumerate() {
        let moved = original.get(i).map(|o| o.id != r.id).unwrap_or(true);
        let auto = if moved { ",AutoSort=0" } else { "" };
        sql.push_str(&format!(
            "UPDATE dbo.MPERuleToMsgSourceType SET SortOrder={}{} WHERE MsgSourceTypeID={source} AND MPERuleRegexID={};\n",
            i + 1, auto, r.regex_id
        ));
    }
    sql.push_str("COMMIT TRANSACTION;\nEND TRY\nBEGIN CATCH\nIF @@TRANCOUNT>0 ROLLBACK TRANSACTION;\nTHROW;\nEND CATCH;\n");
    Ok(sql)
}

pub async fn save_order(c: &mut EmdbClient, source: i32, original: &[BrowserRule], changed: &[BrowserRule]) -> Result<Vec<BrowserRule>> {
    c.v2_query(&order_sql(source, original, changed)?).await?;
    browser(c, source).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rule() -> DbRule {
        let mut maps = BTreeMap::new();
        maps.insert("tag1".into(), "18453".into());
        DbRule {
            name: "SQL Server Authentication".into(),
            common_event_id: Some(1),
            regex: r"COMP=(?<dname>[^\s]+)".into(),
            sources: vec![81],
            subrules: vec![DbSubRule {
                name: "Successful Authentication".into(),
                common_event_id: Some(1),
                maps,
                sort_order: 10,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn save_sql_creates_custom_rule_and_subrule() {
        let sql = save_sql(&sample_rule(), None).unwrap();
        assert!(sql.contains("BEGIN TRANSACTION"));
        assert!(sql.contains("INSERT dbo.MPERuleRegex"));
        assert!(sql.contains("MapTag1"));
        assert!(sql.contains("COMMIT TRANSACTION"));
        assert!(sql.contains("SQL Server Authentication"));
    }

    #[test]
    fn system_rules_cannot_be_saved() {
        let mut rule = sample_rule();
        rule.id = Some(12);
        rule.regex_id = Some(12);
        let err = save_sql(&rule, Some(&rule)).unwrap_err().to_string();
        assert!(err.contains("read-only"));
    }

    #[test]
    fn order_sql_rewrites_sort_order() {
        let original = vec![
            BrowserRule { id: 1, regex_id: 10, name: "A".into(), regex: String::new(), sort_order: 1, sort_above: String::new(), auto_sort: true, status: RuleStatus::Production },
            BrowserRule { id: 2, regex_id: 20, name: "B".into(), regex: String::new(), sort_order: 2, sort_above: String::new(), auto_sort: true, status: RuleStatus::Production },
        ];
        let changed = vec![original[1].clone(), original[0].clone()];
        let sql = order_sql(81, &original, &changed).unwrap();
        assert!(sql.contains("SET SortOrder=1,AutoSort=0"));
        assert!(sql.contains("MPERuleRegexID=20"));
    }
}
