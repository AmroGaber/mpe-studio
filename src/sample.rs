use crate::model::{ParserDraft, RuleStatus, SubRule};
use std::collections::BTreeMap;

pub const SAMPLE_LOG: &str = r"6/18/2007 2:36 PM TYPE=Information USER=NT AUTHORITY\SYSTEM COMP=DBSERVER SORC=MSSQLSERVER CATG=Logon EVID=17055 MESG=18453 : Login succeeded for  user ''NT AUTHORITY\SYSTEM''. Connection: Trusted.";

pub const SAMPLE_REGEX: &str = r"COMP=(?<dname>[^\s]+)\s+SORC=MSSQLSERVER\s+CATG=.+?\s+EVID=17055\s+MESG=(?<tag1>18453|18454|18455|18456).+?user\s+''(?<login>[^']+)''";

pub fn sample_draft() -> ParserDraft {
    let mut maps_ok = BTreeMap::new();
    maps_ok.insert("tag1".into(), "18453".into());
    let mut maps_fail = BTreeMap::new();
    maps_fail.insert("tag1".into(), "18456".into());

    ParserDraft {
        id: "sql-server-auth".into(),
        name: "SQL Server Authentication".into(),
        author: "mpe-studio".into(),
        version: "1.0.0".into(),
        vendor: "Microsoft".into(),
        log_source_type: "Microsoft SQL Server".into(),
        log_source_types: vec!["Microsoft SQL Server".into()],
        common_event: "Authentication Activity".into(),
        status: RuleStatus::Development,
        description: "Sample base rule for Microsoft SQL Server authentication messages.".into(),
        assembly_regex: crate::tags::assemble_regex(SAMPLE_REGEX),
        base_regex: SAMPLE_REGEX.into(),
        scratch_pad: String::new(),
        is_custom: true,
        is_base_rule: true,
        source_rule_id: None,
        sub_rules: vec![
            SubRule {
                name: "MS-AppLog Msg 18453: Successful Authentication".into(),
                common_event: "Authentication Success".into(),
                maps: maps_ok,
                sort_order: 10,
                ..SubRule::default()
            },
            SubRule {
                name: "MS-AppLog Msg 18456: Failed Authentication".into(),
                common_event: "Authentication Failure".into(),
                maps: maps_fail,
                sort_order: 20,
                ..SubRule::default()
            },
        ],
        sample_logs: vec![SAMPLE_LOG.into()],
        guide: include_str!("../catalog/parsers/sql-server-auth/GUIDE.md").into(),
    }
}
