use crate::model::{CommonEvent, LogSourceType, ParserDraft, RuleStatus, RuleSummary, SubRule};
use anyhow::{anyhow, Context, Result};
use std::collections::{BTreeMap, HashMap};
use futures::TryStreamExt;
use tiberius::{AuthMethod, Client, Config, QueryItem};
use tokio::net::TcpStream;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

pub struct EmdbClient {
    client: Client<Compat<TcpStream>>,
}

#[derive(Clone)]
pub struct ConnectParams {
    pub server: String,
    pub database: String,
    pub username: String,
    pub password: String,
}

impl EmdbClient {
    pub async fn connect(params: &ConnectParams) -> Result<Self> {
        let (host, port) = split_host_port(&params.server);
        let mut config = Config::new();
        config.host(&host);
        config.port(port);
        config.database(&params.database);
        config.authentication(AuthMethod::sql_server(&params.username, &params.password));
        config.trust_cert();

        let tcp = TcpStream::connect(config.get_addr())
            .await
            .with_context(|| format!("Could not reach SQL Server at {host}:{port}"))?;
        tcp.set_nodelay(true)?;
        let client = Client::connect(config, tcp.compat_write())
            .await
            .context("SQL Server login failed")?;
        Ok(Self { client })
    }

    pub async fn load_log_source_types(&mut self) -> Result<Vec<LogSourceType>> {
        let cols = self.columns("MsgSourceType").await?;
        let id_col = pick_col(&cols, &["MsgSourceTypeID", "MsgSourceTypeId", "ID"])?;
        let name_col = pick_col(&cols, &["Name", "MsgSourceTypeName", "ShortDesc"])?;
        let system_col = cols
            .iter()
            .find(|c| eq_any(c, &["IsSystem", "SystemRecord", "IsSystemMST"]));

        let sql = if let Some(sys) = system_col {
            format!("SELECT [{id_col}], [{name_col}], [{sys}] FROM dbo.MsgSourceType ORDER BY [{name_col}]")
        } else {
            format!("SELECT [{id_col}], [{name_col}] FROM dbo.MsgSourceType ORDER BY [{name_col}]")
        };

        let rows = self.query_rows(&sql).await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                Some(LogSourceType {
                    id: row.get_i32(0)?,
                    name: row.get_string(1).unwrap_or_default(),
                    is_system: row.get_bool(2).unwrap_or(true),
                })
            })
            .collect())
    }

    pub async fn load_common_events(&mut self) -> Result<Vec<CommonEvent>> {
        for table in ["CommonEvent", "MsgClass", "MPECommonEvent"] {
            if self.table_exists(table).await? {
                let cols = self.columns(table).await?;
                let id_col = pick_col(&cols, &["CommonEventID", "CommonEventId", "MsgClassID", "ID"])?;
                let name_col = pick_col(&cols, &["Name", "CommonEventName", "MsgClassName"])?;
                let sql = format!("SELECT [{id_col}], [{name_col}] FROM dbo.[{table}] ORDER BY [{name_col}]");
                let rows = self.query_rows(&sql).await?;
                return Ok(rows
                    .into_iter()
                    .filter_map(|row| {
                        Some(CommonEvent {
                            id: row.get_i32(0)?,
                            name: row.get_string(1).unwrap_or_default(),
                        })
                    })
                    .collect());
            }
        }
        Ok(Vec::new())
    }

    pub async fn load_rule_summaries(&mut self) -> Result<Vec<RuleSummary>> {
        let rule_cols = self.columns("MPERule").await?;
        let id_col = pick_col(&rule_cols, &["MPERuleID", "MPERuleId"])?;
        let name_col = pick_col(&rule_cols, &["Name"])?;
        let status_col = pick_col(&rule_cols, &["RuleStatus", "Status"]).ok();
        let base_col = pick_col(&rule_cols, &["IsBaseRule"]).ok();
        let parent_col = pick_col(&rule_cols, &["BaseRuleID", "BaseRuleId"]).ok();
        let event_col = pick_col(&rule_cols, &["CommonEventID", "CommonEventId"]).ok();
        let record_col = pick_col(&rule_cols, &["RecordStatus"]).ok();

        let mut select = vec![
            format!("r.[{id_col}]"),
            format!("r.[{name_col}]"),
        ];
        select.push(status_col.as_ref().map(|c| format!("r.[{c}]")).unwrap_or("1".into()));
        select.push(base_col.as_ref().map(|c| format!("r.[{c}]")).unwrap_or("1".into()));
        select.push(parent_col.as_ref().map(|c| format!("r.[{c}]")).unwrap_or("NULL".into()));
        select.push(event_col.as_ref().map(|c| format!("r.[{c}]")).unwrap_or("NULL".into()));

        let mut sql = format!("SELECT {} FROM dbo.MPERule r", select.join(", "));
        if let Some(record) = record_col {
            sql.push_str(&format!(" WHERE r.[{record}] = 1"));
        }
        sql.push_str(&format!(" ORDER BY r.[{name_col}]"));

        let events = self.load_common_events().await.unwrap_or_default();
        let event_map: HashMap<i32, String> = events.into_iter().map(|e| (e.id, e.name)).collect();
        let source_map = self.rule_source_types().await.unwrap_or_default();

        let rows = self.query_rows(&sql).await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                let id = row.get_i32(0)?;
                let name = row.get_string(1).unwrap_or_default();
                let is_custom = id >= 1_000_000 || name.to_ascii_lowercase().contains("custom");
                Some(RuleSummary {
                    id,
                    name,
                    status: RuleStatus::from_db(row.get_i32(2).unwrap_or(3)),
                    is_base_rule: row.get_bool(3).unwrap_or(true) || row.get_i32(3).unwrap_or(1) == 1,
                    base_rule_id: row.get_i32(4),
                    common_event: row
                        .get_i32(5)
                        .and_then(|eid| event_map.get(&eid).cloned())
                        .unwrap_or_default(),
                    is_custom,
                    log_source_types: source_map.get(&id).cloned().unwrap_or_default(),
                })
            })
            .collect())
    }

    pub async fn load_rule(&mut self, rule_id: i32) -> Result<ParserDraft> {
        let rule_cols = self.columns("MPERule").await?;
        let id_col = pick_col(&rule_cols, &["MPERuleID", "MPERuleId"])?;
        let sql = format!("SELECT * FROM dbo.MPERule WHERE [{id_col}] = {rule_id}");
        let rows = self.query_named(&sql).await?;
        let row = rows
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("MPE rule {rule_id} was not found"))?;

        let regex_id = row.i32_any(&["MPERuleRegexID", "MPERuleRegexId"]);
        let (tagged, assembled) = if let Some(rid) = regex_id {
            self.load_regex(rid).await.unwrap_or_default()
        } else {
            (
                row.string_any(&["RegexTagged", "Regex", "BaseRegex"]),
                row.string_any(&["AssemblyRegex", "RegexAssembled"]),
            )
        };

        let events = self.load_common_events().await.unwrap_or_default();
        let event_name = row
            .i32_any(&["CommonEventID", "CommonEventId"])
            .and_then(|id| events.into_iter().find(|e| e.id == id).map(|e| e.name))
            .unwrap_or_default();

        let source_map = self.rule_source_types().await.unwrap_or_default();
        let sources = source_map.get(&rule_id).cloned().unwrap_or_default();
        let is_base = row
            .bool_any(&["IsBaseRule"])
            .unwrap_or_else(|| row.i32_any(&["IsBaseRule"]).unwrap_or(1) == 1);

        let mut draft = ParserDraft {
            id: format!("emdb-{rule_id}"),
            name: row.string_any(&["Name"]),
            author: String::new(),
            version: format!(
                "{}.{}",
                row.i32_any(&["VersionMajor"]).unwrap_or(1),
                row.i32_any(&["VersionMinor"]).unwrap_or(0)
            ),
            vendor: String::new(),
            log_source_type: sources.first().cloned().unwrap_or_default(),
            log_source_types: sources,
            common_event: event_name,
            status: RuleStatus::from_db(row.i32_any(&["RuleStatus", "Status"]).unwrap_or(3)),
            description: row.string_any(&["ShortDesc", "Description", "Notes"]),
            assembly_regex: assembled,
            base_regex: tagged,
            scratch_pad: String::new(),
            is_custom: rule_id >= 1_000_000,
            is_base_rule: is_base,
            source_rule_id: Some(rule_id),
            sub_rules: Vec::new(),
            sample_logs: Vec::new(),
            guide: String::new(),
        };

        if is_base {
            draft.sub_rules = self.load_subrules(rule_id).await.unwrap_or_default();
        } else if let Some(parent) = row.i32_any(&["BaseRuleID", "BaseRuleId"]) {
            let parent_draft = Box::pin(self.load_rule(parent)).await?;
            draft.base_regex = parent_draft.base_regex;
            draft.assembly_regex = parent_draft.assembly_regex;
            draft.sub_rules = parent_draft.sub_rules;
        }

        if draft.assembly_regex.trim().is_empty() {
            draft.assembly_regex = crate::tags::assemble_regex(&draft.base_regex);
        }
        Ok(draft)
    }

    async fn load_subrules(&mut self, base_rule_id: i32) -> Result<Vec<SubRule>> {
        let cols = self.columns("MPERule").await?;
        let parent = pick_col(&cols, &["BaseRuleID", "BaseRuleId"])?;
        let base_flag = pick_col(&cols, &["IsBaseRule"]).ok();
        let mut sql = format!("SELECT * FROM dbo.MPERule WHERE [{parent}] = {base_rule_id}");
        if let Some(flag) = base_flag {
            sql.push_str(&format!(" AND [{flag}] = 0"));
        }
        let rows = self.query_named(&sql).await?;
        let events = self.load_common_events().await.unwrap_or_default();
        Ok(rows
            .into_iter()
            .map(|row| {
                let mut maps = BTreeMap::new();
                for (key, value) in row.strings() {
                    if let Some(tag) = map_column_to_tag(&key) {
                        if !value.trim().is_empty() {
                            maps.insert(tag, value);
                        }
                    }
                }
                let event_name = row
                    .i32_any(&["CommonEventID", "CommonEventId"])
                    .and_then(|id| events.iter().find(|e| e.id == id).map(|e| e.name.clone()))
                    .unwrap_or_default();
                SubRule {
                    id: row.i32_any(&["MPERuleID", "MPERuleId"]),
                    name: row.string_any(&["Name"]),
                    common_event: event_name,
                    is_custom: row.i32_any(&["MPERuleID", "MPERuleId"]).unwrap_or(0) >= 1_000_000,
                    sort_order: row.i32_any(&["SortOrder"]).unwrap_or(100),
                    maps,
                }
            })
            .collect())
    }

    async fn load_regex(&mut self, regex_id: i32) -> Result<(String, String)> {
        if !self.table_exists("MPERuleRegex").await? {
            return Ok((String::new(), String::new()));
        }
        let cols = self.columns("MPERuleRegex").await?;
        let id_col = pick_col(&cols, &["MPERuleRegexID", "MPERuleRegexId", "ID"])?;
        let sql = format!("SELECT * FROM dbo.MPERuleRegex WHERE [{id_col}] = {regex_id}");
        let rows = self.query_named(&sql).await?;
        let row = rows
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("Regex {regex_id} was not found"))?;
        Ok((
            row.string_any(&["RegexTagged", "TaggedRegex", "Regex"]),
            row.string_any(&["RegexAssembled", "AssemblyRegex", "AssembledRegex", "Regex"]),
        ))
    }

    async fn rule_source_types(&mut self) -> Result<HashMap<i32, Vec<String>>> {
        if !self.table_exists("MPERuleToMsgSourceType").await? {
            return Ok(HashMap::new());
        }
        let sql = "SELECT r.MPERuleID, t.Name
                   FROM dbo.MPERuleToMsgSourceType r
                   INNER JOIN dbo.MsgSourceType t ON t.MsgSourceTypeID = r.MsgSourceTypeID";
        match self.query_rows(sql).await {
            Ok(rows) => {
                let mut map: HashMap<i32, Vec<String>> = HashMap::new();
                for row in rows {
                    if let (Some(id), Some(name)) = (row.get_i32(0), row.get_string(1)) {
                        map.entry(id).or_default().push(name);
                    }
                }
                Ok(map)
            }
            Err(_) => Ok(HashMap::new()),
        }
    }

    pub(crate) async fn v2_query(&mut self, sql: &str) -> Result<Vec<Vec<Option<String>>>> {
        use tiberius::ColumnData;
        let mut stream = self.client.simple_query(sql).await?;
        let mut out = Vec::new();
        while let Some(item) = stream.try_next().await? {
            if let QueryItem::Row(row) = item {
                let mut values = Vec::new();
                for (_, data) in row.cells() {
                    values.push(match data {
                        ColumnData::U8(v) => v.map(|x| x.to_string()),
                        ColumnData::I16(v) => v.map(|x| x.to_string()),
                        ColumnData::I32(v) => v.map(|x| x.to_string()),
                        ColumnData::I64(v) => v.map(|x| x.to_string()),
                        ColumnData::Bit(v) => v.map(|x| if x { "1".into() } else { "0".into() }),
                        ColumnData::String(v) => v.as_ref().map(|x| x.to_string()),
                        ColumnData::Binary(v) => {
                            v.as_ref().map(|x| x.iter().map(|b| format!("{b:02X}")).collect())
                        }
                        _ => None,
                    });
                }
                out.push(values);
            }
        }
        Ok(out)
    }

    async fn table_exists(&mut self, table: &str) -> Result<bool> {
        let sql = format!(
            "SELECT 1 FROM INFORMATION_SCHEMA.TABLES WHERE TABLE_NAME = '{}'",
            table.replace('\'', "")
        );
        Ok(!self.query_rows(&sql).await?.is_empty())
    }

    async fn columns(&mut self, table: &str) -> Result<Vec<String>> {
        let sql = format!(
            "SELECT COLUMN_NAME FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_NAME = '{}' ORDER BY ORDINAL_POSITION",
            table.replace('\'', "")
        );
        Ok(self
            .query_rows(&sql)
            .await?
            .into_iter()
            .filter_map(|r| r.get_string(0))
            .collect())
    }

    async fn query_rows(&mut self, sql: &str) -> Result<Vec<SimpleRow>> {
        let mut stream = self.client.simple_query(sql).await?;
        let mut rows = Vec::new();
        while let Some(item) = stream.try_next().await? {
            if let QueryItem::Row(row) = item {
                rows.push(SimpleRow { row });
            }
        }
        Ok(rows)
    }

    async fn query_named(&mut self, sql: &str) -> Result<Vec<NamedRow>> {
        let mut stream = self.client.simple_query(sql).await?;
        let mut rows = Vec::new();
        while let Some(item) = stream.try_next().await? {
            if let QueryItem::Row(row) = item {
                rows.push(NamedRow { row });
            }
        }
        Ok(rows)
    }
}

struct SimpleRow {
    row: tiberius::Row,
}

impl SimpleRow {
    fn get_i32(&self, idx: usize) -> Option<i32> {
        row_i32(&self.row, idx)
    }

    fn get_bool(&self, idx: usize) -> Option<bool> {
        row_bool(&self.row, idx)
    }

    fn get_string(&self, idx: usize) -> Option<String> {
        row_string(&self.row, idx)
    }
}

fn row_i32(row: &tiberius::Row, idx: usize) -> Option<i32> {
    row.try_get::<i32, _>(idx)
        .ok()
        .flatten()
        .or_else(|| row.try_get::<i16, _>(idx).ok().flatten().map(i32::from))
        .or_else(|| row.try_get::<u8, _>(idx).ok().flatten().map(i32::from))
        .or_else(|| {
            row.try_get::<i64, _>(idx)
                .ok()
                .flatten()
                .and_then(|v| i32::try_from(v).ok())
        })
}

fn row_bool(row: &tiberius::Row, idx: usize) -> Option<bool> {
    row.try_get::<bool, _>(idx)
        .ok()
        .flatten()
        .or_else(|| row_i32(row, idx).map(|v| v != 0))
}

fn row_string(row: &tiberius::Row, idx: usize) -> Option<String> {
    row.try_get::<&str, _>(idx)
        .ok()
        .flatten()
        .map(|s| s.to_string())
}

struct NamedRow {
    row: tiberius::Row,
}

impl NamedRow {
    fn columns(&self) -> Vec<String> {
        self.row
            .columns()
            .iter()
            .map(|c| c.name().to_string())
            .collect()
    }

    fn idx(&self, names: &[&str]) -> Option<usize> {
        let cols = self.columns();
        cols.iter().position(|c| names.iter().any(|n| c.eq_ignore_ascii_case(n)))
    }

    fn i32_any(&self, names: &[&str]) -> Option<i32> {
        let idx = self.idx(names)?;
        row_i32(&self.row, idx)
    }

    fn bool_any(&self, names: &[&str]) -> Option<bool> {
        let idx = self.idx(names)?;
        row_bool(&self.row, idx)
    }

    fn string_any(&self, names: &[&str]) -> String {
        self.idx(names)
            .and_then(|idx| row_string(&self.row, idx))
            .unwrap_or_default()
    }

    fn strings(&self) -> Vec<(String, String)> {
        self.columns()
            .into_iter()
            .enumerate()
            .filter_map(|(i, name)| row_string(&self.row, i).map(|v| (name, v)))
            .collect()
    }
}

fn split_host_port(server: &str) -> (String, u16) {
    let trimmed = server.trim();
    if trimmed == "." || trimmed.eq_ignore_ascii_case("(local)") {
        return ("localhost".into(), 1433);
    }
    if let Some((host, port)) = trimmed.rsplit_once(',') {
        if let Ok(p) = port.trim().parse() {
            return (host.trim().to_string(), p);
        }
    }
    if let Some((host, port)) = trimmed.rsplit_once(':') {
        if host.contains('.') || host.eq_ignore_ascii_case("localhost") {
            if let Ok(p) = port.trim().parse() {
                return (host.trim().to_string(), p);
            }
        }
    }
    (trimmed.to_string(), 1433)
}

fn pick_col(cols: &[String], names: &[&str]) -> Result<String> {
    cols.iter()
        .find(|c| names.iter().any(|n| c.eq_ignore_ascii_case(n)))
        .cloned()
        .ok_or_else(|| anyhow!("Expected one of {names:?} in {cols:?}"))
}

fn eq_any(value: &str, names: &[&str]) -> bool {
    names.iter().any(|n| value.eq_ignore_ascii_case(n))
}

fn map_column_to_tag(column: &str) -> Option<String> {
    let lower = column.to_ascii_lowercase();
    let tag = if let Some(rest) = lower.strip_prefix("map") {
        rest.to_string()
    } else {
        return None;
    };
    Some(match tag.as_str() {
        "vmid" => "vmid".into(),
        other => other.to_string(),
    })
}
