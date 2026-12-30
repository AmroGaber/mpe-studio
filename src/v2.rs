use eframe::egui::{self, text::LayoutJob, Color32, FontId, RichText, Sense, TextFormat, Vec2};
use mpe_studio::db::{self, BrowserRule, DbInfo, DbRule, DbSubRule};
use mpe_studio::emdb::{ConnectParams, EmdbClient};
use mpe_studio::llx::{self, ImportedLog};
use mpe_studio::model::{AppSettings, RuleStatus};
use mpe_studio::sample::{SAMPLE_LOG, SAMPLE_REGEX};
use mpe_studio::settings::{load_settings, save_settings};
use mpe_studio::testing::{self, Job, ResultRow, RunResult, Summary};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab { Offline, Database, Community }

impl Tab {
    fn idx(self) -> usize { if self == Tab::Database { 1 } else { 0 } }
}

struct Workspace {
    rule: DbRule,
    logs: Arc<Vec<ImportedLog>>,
    result: Option<RunResult>,
    selected: BTreeSet<usize>,
    active: Option<usize>,
    timeout: u64,
    display: bool,
    stale: bool,
    popup: bool,
    multi: Option<i32>,
    highlight: Option<String>,
    filter: usize,
    changed: Option<Instant>,
    preview: Option<ResultRow>,
    preview_rx: Option<Receiver<(u64, Option<ResultRow>)>>,
    generation: u64,
    validation: Option<String>,
}

impl Workspace {
    fn new(offline: bool) -> Self {
        let mut rule = DbRule::default();
        let mut logs = Vec::new();
        if offline {
            rule.name = "Offline Regex".into();
            rule.regex = SAMPLE_REGEX.into();
            logs.push(ImportedLog { message: SAMPLE_LOG.into(), ..Default::default() });
        }
        Self {
            rule,
            logs: Arc::new(logs),
            result: None,
            selected: BTreeSet::new(),
            active: if offline { Some(0) } else { None },
            timeout: 100,
            display: true,
            stale: false,
            popup: false,
            multi: None,
            highlight: None,
            filter: 0,
            changed: if offline { Some(Instant::now()) } else { None },
            preview: None,
            preview_rx: None,
            generation: 0,
            validation: None,
        }
    }

    fn invalidate(&mut self) {
        self.stale = self.result.is_some();
        self.preview = None;
        self.generation += 1;
        self.changed = Some(Instant::now());
    }

    fn reset_results(&mut self) {
        self.result = None;
        self.stale = false;
        self.popup = false;
        self.preview = None;
        self.generation += 1;
        self.changed = Some(Instant::now());
    }

    fn clear_selected(&mut self) {
        if self.selected.is_empty() { return; }
        let logs = Arc::make_mut(&mut self.logs);
        let mut i = 0;
        logs.retain(|_| {
            let keep = !self.selected.contains(&i);
            i += 1;
            keep
        });
        self.selected.clear();
        self.active = if self.logs.is_empty() { None } else { Some(0) };
        self.reset_results();
    }

    fn clear_all(&mut self) {
        self.logs = Arc::new(Vec::new());
        self.selected.clear();
        self.active = None;
        self.reset_results();
    }
}

enum Msg {
    Connected(ConnectParams, DbInfo),
    Browser(i32, Vec<BrowserRule>),
    Loaded(DbRule, String),
    MultiLoaded(i32, Vec<DbRule>),
    Imported(usize, Vec<ImportedLog>),
    Error(String),
}

struct TestTask {
    tab: usize,
    rx: Receiver<Result<RunResult, String>>,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicUsize>,
    total: usize,
}

#[derive(Clone)]
enum Pending {
    Load(i32),
    New,
    Disconnect,
}

struct SubEditor {
    index: Option<usize>,
    sub: DbSubRule,
    new_field: String,
    event_filter: String,
    error: String,
}

pub struct Studio {
    tab: Tab,
    ws: [Workspace; 2],
    settings: AppSettings,
    password: String,
    connection: Option<ConnectParams>,
    info: DbInfo,
    events: Arc<HashMap<i32, String>>,
    runtime: tokio::runtime::Runtime,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    busy: bool,
    test: Option<TestTask>,
    status: String,
    error: String,
    show_connect: bool,
    show_browser: bool,
    show_save: bool,
    show_details: bool,
    browser_source: Option<i32>,
    browser_filter: String,
    browser_rule_filter: String,
    browser_status: Option<RuleStatus>,
    browser_type: usize,
    browser_rules: Vec<BrowserRule>,
    browser_original: Vec<BrowserRule>,
    browser_selected: Option<i32>,
    original: DbRule,
    manual: Option<usize>,
    manual_text: String,
    manual_multiline: bool,
    source_filter: String,
    source_selected_only: bool,
    event_filter: String,
    sub_editor: Option<SubEditor>,
    sub_selected: Option<usize>,
    pending: Option<Pending>,
}

impl Studio {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::light());
        let (tx, rx) = mpsc::channel();
        Self {
            tab: Tab::Offline,
            ws: [Workspace::new(true), Workspace::new(false)],
            settings: load_settings(),
            password: String::new(),
            connection: None,
            info: DbInfo::default(),
            events: Arc::new(HashMap::new()),
            runtime: tokio::runtime::Runtime::new().expect("tokio runtime"),
            tx,
            rx,
            busy: false,
            test: None,
            status: "Ready. Offline Regex Tester works without a database connection.".into(),
            error: String::new(),
            show_connect: false,
            show_browser: false,
            show_save: false,
            show_details: false,
            browser_source: None,
            browser_filter: String::new(),
            browser_rule_filter: String::new(),
            browser_status: None,
            browser_type: 0,
            browser_rules: Vec::new(),
            browser_original: Vec::new(),
            browser_selected: None,
            original: DbRule::default(),
            manual: None,
            manual_text: String::new(),
            manual_multiline: false,
            source_filter: String::new(),
            source_selected_only: false,
            event_filter: String::new(),
            sub_editor: None,
            sub_selected: None,
            pending: None,
        }
    }

    fn dirty(&self) -> bool { self.ws[1].rule != self.original }
    fn order_dirty(&self) -> bool {
        self.browser_rules.iter().map(|r| r.id).ne(self.browser_original.iter().map(|r| r.id))
    }

    fn db_task<F, Fut>(&mut self, status: &str, f: F)
    where
        F: FnOnce(EmdbClient) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = anyhow::Result<Msg>> + Send + 'static,
    {
        if self.busy { return; }
        let Some(params) = self.connection.clone() else {
            self.show_connect = true;
            return;
        };
        self.busy = true;
        self.error.clear();
        self.status = status.into();
        let tx = self.tx.clone();
        let rt = self.runtime.handle().clone();
        std::thread::spawn(move || {
            let msg = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                rt.block_on(async move {
                    let c = EmdbClient::connect(&params).await?;
                    f(c).await
                })
            }));
            let msg = match msg {
                Ok(Ok(m)) => m,
                Ok(Err(e)) => Msg::Error(format!("{e:#}")),
                Err(_) => Msg::Error("The database task stopped unexpectedly.".into()),
            };
            let _ = tx.send(msg);
        });
    }

    fn connect(&mut self) {
        if self.busy { return; }
        let params = ConnectParams {
            server: self.settings.server.trim().to_string(),
            database: self.settings.database.trim().to_string(),
            username: self.settings.username.trim().to_string(),
            password: self.password.clone(),
        };
        let _ = save_settings(&self.settings);
        self.busy = true;
        self.error.clear();
        self.status = "Connecting to database...".into();
        let tx = self.tx.clone();
        let rt = self.runtime.handle().clone();
        std::thread::spawn(move || {
            let result = rt.block_on(async {
                let work = async {
                    let mut c = EmdbClient::connect(&params).await?;
                    db::info(&mut c).await
                };
                match tokio::time::timeout(Duration::from_secs(30), work).await {
                    Ok(r) => r,
                    Err(_) => Err(anyhow::anyhow!("The database connection timed out")),
                }
            });
            let msg = match result {
                Ok(info) => Msg::Connected(params, info),
                Err(e) => Msg::Error(format!("{e:#}")),
            };
            let _ = tx.send(msg);
        });
    }

    fn source_name(&self, id: i32) -> String {
        self.info.sources.iter().find(|s| s.id == id).map(|s| s.name.clone())
            .unwrap_or_else(|| format!("Source type {id}"))
    }

    fn load_browser(&mut self, source: i32) {
        self.db_task("Loading rules...", move |mut c| async move {
            Ok(Msg::Browser(source, db::browser(&mut c, source).await?))
        });
    }

    fn request(&mut self, action: Pending) {
        if self.busy || self.test.is_some() { return; }
        if self.dirty() {
            self.pending = Some(action);
        } else {
            self.execute(action);
        }
    }

    fn execute(&mut self, action: Pending) {
        match action {
            Pending::Load(id) => {
                self.db_task("Loading rule...", move |mut c| async move {
                    let r = db::load(&mut c, id).await?;
                    let name = r.name.clone();
                    Ok(Msg::Loaded(r, format!("Loaded rule {name}.")))
                });
            }
            Pending::New => {
                let mut r = DbRule::default();
                if let Some(s) = self.browser_source { r.sources.push(s); }
                self.set_db_rule(r);
                self.show_details = true;
                self.status = "Created a new rule.".into();
            }
            Pending::Disconnect => {
                self.connection = None;
                self.password.clear();
                self.info = DbInfo::default();
                self.events = Arc::new(HashMap::new());
                self.browser_rules.clear();
                self.browser_original.clear();
                self.browser_source = None;
                self.browser_selected = None;
                self.show_browser = false;
                self.show_save = false;
                self.set_db_rule(DbRule::default());
                self.status = "Disconnected.".into();
            }
        }
    }

    fn set_db_rule(&mut self, rule: DbRule) {
        self.original = rule.clone();
        self.ws[1].rule = rule;
        self.ws[1].multi = None;
        self.ws[1].reset_results();
        self.ws[1].highlight = None;
        self.sub_selected = None;
        self.sub_editor = None;
    }

    fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            self.busy = false;
            match msg {
                Msg::Connected(params, info) => {
                    self.status = format!("Connected to {} on {}.", params.database, params.server);
                    self.events = Arc::new(info.events.iter().map(|e| (e.id, e.name.clone())).collect());
                    self.info = info;
                    self.connection = Some(params);
                    self.show_connect = false;
                    self.show_browser = true;
                }
                Msg::Browser(source, rules) => {
                    self.browser_source = Some(source);
                    self.status = format!("Loaded {} rules for {}.", rules.len(), self.source_name(source));
                    self.browser_original = rules.clone();
                    self.browser_rules = rules;
                    self.browser_selected = None;
                }
                Msg::Loaded(rule, status) => {
                    let refresh = self.browser_source;
                    self.set_db_rule(rule);
                    self.show_browser = false;
                    self.show_save = false;
                    self.status = status;
                    if !self.order_dirty() {
                        if let Some(src) = refresh { self.load_browser(src); }
                    }
                }
                Msg::MultiLoaded(source, rules) => {
                    self.ws[1].multi = Some(source);
                    self.show_browser = false;
                    self.start_test(1, rules);
                }
                Msg::Imported(tab, mut logs) => {
                    for l in &mut logs {
                        if let Some(id) = l.source_type_id {
                            if let Some(s) = self.info.sources.iter().find(|s| s.id == id) {
                                l.source_type = s.name.clone();
                            }
                        }
                    }
                    let count = logs.len();
                    self.add_logs(tab, logs);
                    self.status = format!("Imported {count} logs from LLX.");
                }
                Msg::Error(e) => {
                    self.error = e;
                    self.status = "Operation failed.".into();
                }
            }
        }

        if let Some(t) = &self.test {
            match t.rx.try_recv() {
                Ok(result) => {
                    let tab = t.tab;
                    self.test = None;
                    match result {
                        Ok(r) => {
                            self.status = format!(
                                "Tested {} logs: {} matched, {} unmatched, {} timed out{}.",
                                r.summary.processed, r.summary.matched, r.summary.unmatched, r.summary.timed_out,
                                if r.summary.cancelled { " (cancelled)" } else { "" }
                            );
                            let w = &mut self.ws[tab];
                            w.result = Some(r);
                            w.stale = false;
                            w.preview = None;
                            w.popup = true;
                        }
                        Err(e) => {
                            self.error = e;
                            self.status = "Test failed.".into();
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.test = None;
                    self.error = "The test stopped unexpectedly.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        for i in 0..2 {
            let w = &mut self.ws[i];
            if let Some(rx) = &w.preview_rx {
                match rx.try_recv() {
                    Ok((generation, row)) => {
                        if generation == w.generation { w.preview = row; }
                        w.preview_rx = None;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => w.preview_rx = None,
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            if let Some(changed) = w.changed {
                if changed.elapsed() >= Duration::from_millis(350) && w.preview_rx.is_none() {
                    w.changed = None;
                    w.validation = if w.rule.regex.trim().is_empty() {
                        None
                    } else {
                        testing::prepare(&w.rule.regex, w.rule.ignore_case, w.rule.multiline)
                            .err().map(|e| e.to_string())
                    };
                    if w.validation.is_none() && !w.rule.regex.trim().is_empty() && w.multi.is_none() {
                        if let Some(log) = w.active.and_then(|a| w.logs.get(a)).cloned() {
                            let (tx, rx) = mpsc::channel();
                            let generation = w.generation;
                            let rule = w.rule.clone();
                            let events = self.events.clone();
                            let timeout = w.timeout;
                            std::thread::spawn(move || {
                                let result = testing::run(Job {
                                    rules: vec![rule],
                                    logs: Arc::new(vec![log]),
                                    events,
                                    timeout_ms: timeout,
                                    multi: false,
                                    offline: i == 0,
                                    cancel: Arc::new(AtomicBool::new(false)),
                                    progress: Arc::new(AtomicUsize::new(0)),
                                });
                                let _ = tx.send((generation, result.ok().and_then(|r| r.rows.into_iter().next())));
                            });
                            w.preview_rx = Some(rx);
                        }
                    }
                }
            }
        }
    }

    fn add_logs(&mut self, tab: usize, logs: Vec<ImportedLog>) {
        if logs.is_empty() { return; }
        let w = &mut self.ws[tab];
        let first = w.logs.len();
        Arc::make_mut(&mut w.logs).extend(logs);
        if w.active.is_none() { w.active = Some(first); }
        w.reset_results();
    }

    fn import_llx(&mut self, tab: usize) {
        if self.busy || self.test.is_some() { return; }
        if let Some(path) = rfd::FileDialog::new().add_filter("LogRhythm logs", &["llx"]).pick_file() {
            self.busy = true;
            self.error.clear();
            self.status = "Importing LLX file...".into();
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let msg = match std::panic::catch_unwind(|| llx::load(&path)) {
                    Ok(Ok(logs)) => Msg::Imported(tab, logs),
                    Ok(Err(e)) => Msg::Error(format!("{e:#}")),
                    Err(_) => Msg::Error("Could not read the LLX file.".into()),
                };
                let _ = tx.send(msg);
            });
        }
    }

    fn import_text(&mut self, tab: usize) {
        if let Some(path) = rfd::FileDialog::new().add_filter("Log files", &["log", "txt"]).pick_file() {
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let text = decode_text(&bytes);
                    let logs: Vec<_> = text.lines().filter(|l| !l.is_empty())
                        .map(|l| ImportedLog { message: l.to_string(), ..Default::default() }).collect();
                    let count = logs.len();
                    self.add_logs(tab, logs);
                    self.status = format!("Imported {count} logs.");
                }
                Err(e) => self.error = format!("Could not read the log file: {e}"),
            }
        }
    }

    fn run_tests(&mut self, tab: usize) {
        if self.test.is_some() || self.busy { return; }
        if self.ws[tab].logs.is_empty() {
            self.error = "Import logs before running a test.".into();
            return;
        }
        if tab == 1 {
            if let Some(source) = self.ws[1].multi {
                let pending = if self.browser_source == Some(source) && self.order_dirty() {
                    Some(self.browser_rules.iter().map(|r| r.id).collect::<Vec<_>>())
                } else { None };
                self.db_task("Loading all rules for the selected log source type...", move |mut c| async move {
                    let mut rules = db::load_source(&mut c, source).await?;
                    if let Some(order) = pending {
                        let positions: HashMap<i32, usize> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
                        rules.sort_by_key(|r| (
                            if r.is_custom() { 0 } else { 1 },
                            r.id.and_then(|id| positions.get(&id).copied()).unwrap_or(usize::MAX),
                        ));
                    }
                    Ok(Msg::MultiLoaded(source, rules))
                });
                return;
            }
        }
        let rule = self.ws[tab].rule.clone();
        self.start_test(tab, vec![rule]);
    }

    fn start_test(&mut self, tab: usize, mut rules: Vec<DbRule>) {
        if self.ws[tab].logs.is_empty() {
            self.status = "Import logs, then click Test All.".into();
            return;
        }
        if rules.is_empty() {
            self.error = "There are no rules to test.".into();
            return;
        }
        let multi = self.ws[tab].multi.is_some();
        if multi {
            rules.retain(|r| r.status != RuleStatus::Development);
            if rules.is_empty() {
                self.error = "This log source type has no Production or Test rules.".into();
                return;
            }
        }

        let source = if tab == 1 {
            self.ws[tab].multi.or_else(|| self.ws[tab].rule.sources.first().copied())
                .map(|id| self.source_name(id)).unwrap_or_default()
        } else { String::new() };

        // Supply source names for display without changing the stored imported logs.
        let mut logs = self.ws[tab].logs.clone();
        if logs.iter().any(|l| l.source_type.is_empty() || l.source_type_id.is_some()) {
            let names: HashMap<i32, String> = self.info.sources.iter().map(|s| (s.id, s.name.clone())).collect();
            let v = Arc::make_mut(&mut logs);
            for l in v {
                if let Some(name) = l.source_type_id.and_then(|id| names.get(&id)) {
                    l.source_type = name.clone();
                } else if l.source_type.is_empty() {
                    l.source_type = source.clone();
                }
            }
        }

        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicUsize::new(0));
        let total = logs.len();
        let job = Job {
            rules,
            logs,
            events: self.events.clone(),
            timeout_ms: self.ws[tab].timeout,
            multi,
            offline: tab == 0,
            cancel: cancel.clone(),
            progress: progress.clone(),
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| testing::run(job)));
            let r = match r {
                Ok(Ok(v)) => Ok(v),
                Ok(Err(e)) => Err(format!("{e:#}")),
                Err(_) => Err("The test stopped unexpectedly.".into()),
            };
            let _ = tx.send(r);
        });
        self.error.clear();
        self.status = format!("Testing {total} logs...");
        self.test = Some(TestTask { tab, rx, cancel, progress, total });
    }
}

fn decode_text(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && (bytes[..2] == [0xff, 0xfe] || bytes[..2] == [0xfe, 0xff]) {
        let le = bytes[0] == 0xff;
        let units: Vec<u16> = bytes[2..].chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_string()
}

#[path = "v2_ui.rs"]
mod ui;
#[path = "v2_dialogs.rs"]
mod dialogs;
