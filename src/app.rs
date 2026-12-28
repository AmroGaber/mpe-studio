use mpe_studio::catalog;
use mpe_studio::emdb::{ConnectParams, EmdbClient};
use mpe_studio::engine::{highlight_parts, test_draft};
use mpe_studio::model::{
    AppSettings, CatalogEntry, CatalogIndex, LogSourceType, ParserDraft, RuleStatus, RuleSummary,
    SubRule, TestRow, RESULT_COLUMNS,
};
use mpe_studio::sample::sample_draft;
use mpe_studio::settings::{load_settings, save_settings};
use mpe_studio::tags::{assemble_regex, PARSE_TAGS};
use eframe::egui::{self, Color32, RichText};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Screen {
    Start,
    Work,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum WorkTab {
    Rules,
    Community,
}

enum BgMsg {
    Connected {
        rules: Vec<RuleSummary>,
        sources: Vec<LogSourceType>,
    },
    ConnectErr(String),
    RuleLoaded(ParserDraft),
    RuleErr(String),
    Catalog(CatalogIndex, bool),
    CatalogErr(String),
    ParserDownloaded(ParserDraft, String),
    SubmitOk(String),
    SubmitErr(String),
}

pub struct MpeApp {
    screen: Screen,
    tab: WorkTab,
    settings: AppSettings,
    password: String,
    github_token: String,
    status: String,
    error: String,
    runtime: tokio::runtime::Runtime,
    bg: Option<Receiver<BgMsg>>,
    busy: bool,
    connected: bool,
    rules: Vec<RuleSummary>,
    sources: Vec<LogSourceType>,
    rule_filter: String,
    source_filter: String,
    selected_rule: Option<i32>,
    draft: ParserDraft,
    logs_text: String,
    results: Vec<TestRow>,
    timeout_ms: u64,
    catalog: CatalogIndex,
    catalog_online: bool,
    catalog_filter: String,
    selected_catalog: Option<usize>,
    guide_view: String,
    tag_filter: String,
    show_submit: bool,
}

impl MpeApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let settings = load_settings();
        let draft = sample_draft();
        let logs_text = draft.sample_logs.join("\n");
        let catalog = catalog::load_local_index(&catalog::bundled_catalog_dir()).unwrap_or(CatalogIndex {
            name: "Local catalog".into(),
            parsers: Vec::new(),
        });
        Self {
            screen: Screen::Start,
            tab: WorkTab::Rules,
            settings,
            password: String::new(),
            github_token: String::new(),
            status: "Choose Connect, Offline, or Community.".into(),
            error: String::new(),
            runtime: tokio::runtime::Runtime::new().expect("tokio runtime"),
            bg: None,
            busy: false,
            connected: false,
            rules: Vec::new(),
            sources: Vec::new(),
            rule_filter: String::new(),
            source_filter: String::new(),
            selected_rule: None,
            draft,
            logs_text,
            results: Vec::new(),
            timeout_ms: 1000,
            catalog,
            catalog_online: false,
            catalog_filter: String::new(),
            selected_catalog: None,
            guide_view: String::new(),
            tag_filter: String::new(),
            show_submit: false,
        }
    }

    fn poll_bg(&mut self) {
        let Some(rx) = &self.bg else { return };
        match rx.try_recv() {
            Ok(msg) => {
                self.busy = false;
                self.bg = None;
                match msg {
                    BgMsg::Connected { rules, sources } => {
                        self.connected = true;
                        self.rules = rules;
                        self.sources = sources;
                        self.screen = Screen::Work;
                        self.tab = WorkTab::Rules;
                        self.status = format!("Connected. Loaded {} rules.", self.rules.len());
                        self.error.clear();
                    }
                    BgMsg::ConnectErr(err) => {
                        self.error = err;
                        self.status = "Connection failed.".into();
                    }
                    BgMsg::RuleLoaded(draft) => {
                        self.draft = draft;
                        if self.draft.sample_logs.is_empty() {
                            self.draft.sample_logs = split_logs(&self.logs_text);
                        } else {
                            self.logs_text = self.draft.sample_logs.join("\n");
                        }
                        self.status = format!("Loaded rule {}.", self.draft.name);
                        self.run_test();
                    }
                    BgMsg::RuleErr(err) => self.error = err,
                    BgMsg::Catalog(index, online) => {
                        self.catalog = index;
                        self.catalog_online = online;
                        self.screen = Screen::Work;
                        self.tab = WorkTab::Community;
                        self.status = if online {
                            format!("Loaded {} online parsers.", self.catalog.parsers.len())
                        } else {
                            format!("Loaded {} local catalog parsers.", self.catalog.parsers.len())
                        };
                    }
                    BgMsg::CatalogErr(err) => self.error = err,
                    BgMsg::ParserDownloaded(draft, guide) => {
                        self.draft = draft;
                        self.guide_view = guide;
                        self.logs_text = self.draft.sample_logs.join("\n");
                        self.tab = WorkTab::Rules;
                        self.status = format!("Downloaded {}.", self.draft.name);
                        self.run_test();
                    }
                    BgMsg::SubmitOk(url) => {
                        self.show_submit = false;
                        self.status = format!("Pull request opened: {url}");
                    }
                    BgMsg::SubmitErr(err) => self.error = err,
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.busy = false;
                self.bg = None;
                self.error = "Background task stopped unexpectedly.".into();
            }
        }
    }

    fn spawn<F>(&mut self, f: F)
    where
        F: FnOnce() -> BgMsg + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        self.bg = Some(rx);
        self.busy = true;
        thread::spawn(move || {
            let msg = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| {
                BgMsg::CatalogErr("Background task failed.".into())
            });
            let _ = tx.send(msg);
        });
    }

    fn connect(&mut self) {
        let _ = save_settings(&self.settings);
        let params = ConnectParams {
            server: self.settings.server.clone(),
            database: self.settings.database.clone(),
            username: self.settings.username.clone(),
            password: self.password.clone(),
        };
        self.status = "Connecting to LogRhythmEMDB...".into();
        self.error.clear();
        let rt = self.runtime.handle().clone();
        self.spawn(move || {
            rt.block_on(async move {
                match EmdbClient::connect(&params).await {
                    Ok(mut client) => {
                        let rules = client.load_rule_summaries().await;
                        let sources = client.load_log_source_types().await;
                        match (rules, sources) {
                            (Ok(rules), Ok(sources)) => BgMsg::Connected { rules, sources },
                            (Err(e), _) | (_, Err(e)) => BgMsg::ConnectErr(e.to_string()),
                        }
                    }
                    Err(e) => BgMsg::ConnectErr(format!("{e:#}")),
                }
            })
        });
    }

    fn load_rule(&mut self, id: i32) {
        if !self.connected {
            return;
        }
        let params = ConnectParams {
            server: self.settings.server.clone(),
            database: self.settings.database.clone(),
            username: self.settings.username.clone(),
            password: self.password.clone(),
        };
        self.status = format!("Loading rule {id}...");
        let rt = self.runtime.handle().clone();
        self.spawn(move || {
            rt.block_on(async move {
                match EmdbClient::connect(&params).await {
                    Ok(mut client) => match client.load_rule(id).await {
                        Ok(draft) => BgMsg::RuleLoaded(draft),
                        Err(e) => BgMsg::RuleErr(format!("{e:#}")),
                    },
                    Err(e) => BgMsg::RuleErr(format!("{e:#}")),
                }
            })
        });
    }

    fn refresh_catalog(&mut self, online: bool) {
        let owner = self.settings.catalog_owner.clone();
        let repo = self.settings.catalog_repo.clone();
        let branch = self.settings.catalog_branch.clone();
        self.spawn(move || {
            if online {
                match catalog::fetch_remote_index(&owner, &repo, &branch) {
                    Ok(index) => BgMsg::Catalog(index, true),
                    Err(e) => BgMsg::CatalogErr(format!("{e:#}")),
                }
            } else {
                match catalog::load_local_index(&catalog::bundled_catalog_dir()) {
                    Ok(index) => BgMsg::Catalog(index, false),
                    Err(e) => BgMsg::CatalogErr(format!("{e:#}")),
                }
            }
        });
    }

    fn download_selected(&mut self) {
        let Some(idx) = self.selected_catalog else { return };
        let Some(entry) = self.catalog.parsers.get(idx).cloned() else { return };
        let online = self.catalog_online;
        let owner = self.settings.catalog_owner.clone();
        let repo = self.settings.catalog_repo.clone();
        let branch = self.settings.catalog_branch.clone();
        self.spawn(move || {
            let result = if online {
                catalog::fetch_remote_parser(&owner, &repo, &branch, &entry)
            } else {
                catalog::load_local_parser(&catalog::bundled_catalog_dir(), &entry)
            };
            match result {
                Ok((draft, guide)) => BgMsg::ParserDownloaded(draft, guide),
                Err(e) => BgMsg::CatalogErr(format!("{e:#}")),
            }
        });
    }

    fn submit_draft(&mut self) {
        let owner = self.settings.catalog_owner.clone();
        let repo = self.settings.catalog_repo.clone();
        let branch = self.settings.catalog_branch.clone();
        let token = self.github_token.clone();
        let username = self.settings.github_username.clone();
        let mut draft = self.draft.clone();
        draft.author = username.clone();
        draft.sample_logs = split_logs(&self.logs_text);
        self.spawn(move || {
            match catalog::submit_parser_pr(&owner, &repo, &branch, &token, &username, &draft) {
                Ok(url) => BgMsg::SubmitOk(url),
                Err(e) => BgMsg::SubmitErr(format!("{e:#}")),
            }
        });
    }

    fn run_test(&mut self) {
        self.draft.sample_logs = split_logs(&self.logs_text);
        if self.draft.assembly_regex.trim().is_empty() {
            self.draft.assembly_regex = assemble_regex(&self.draft.base_regex);
        }
        self.results = test_draft(&self.draft, &self.draft.sample_logs, self.timeout_ms);
        let matched = self.results.iter().filter(|r| r.matched).count();
        self.status = format!("Tested {} logs, {matched} matched.", self.results.len());
    }

    fn start_offline(&mut self) {
        self.connected = false;
        self.screen = Screen::Work;
        self.tab = WorkTab::Rules;
        self.draft = sample_draft();
        self.logs_text = self.draft.sample_logs.join("\n");
        self.status = "Offline mode. Sample SQL Server parser loaded.".into();
        self.run_test();
    }
}

impl eframe::App for MpeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_bg();
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("MPE Studio");
                ui.separator();
                ui.label(if self.connected {
                    RichText::new("EMDB connected").color(Color32::from_rgb(46, 160, 90))
                } else {
                    RichText::new("Offline").color(Color32::from_rgb(180, 140, 40))
                });
                ui.separator();
                if ui.button("Start").clicked() {
                    self.screen = Screen::Start;
                }
                if ui.selectable_label(self.tab == WorkTab::Rules, "Rules").clicked() {
                    self.tab = WorkTab::Rules;
                    self.screen = Screen::Work;
                }
                if ui.selectable_label(self.tab == WorkTab::Community, "Community").clicked() {
                    self.tab = WorkTab::Community;
                    self.screen = Screen::Work;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.busy {
                        ui.spinner();
                    }
                    ui.label(&self.status);
                });
            });
            if !self.error.is_empty() {
                ui.colored_label(Color32::from_rgb(190, 60, 60), &self.error);
            }
        });

        match self.screen {
            Screen::Start => self.ui_start(ctx),
            Screen::Work => match self.tab {
                WorkTab::Rules => self.ui_rules(ctx),
                WorkTab::Community => self.ui_community(ctx),
            },
        }

        if self.show_submit {
            self.ui_submit(ctx);
        }
    }
}

impl MpeApp {
    fn ui_start(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(24.0);
            ui.heading("Build and test LogRhythm parsers");
            ui.label("Connect to LogRhythmEMDB, work offline, or browse the community catalog. This tool never writes to the SIEM database.");
            ui.add_space(16.0);
            ui.columns(3, |cols| {
                cols[0].group(|ui| {
                    ui.heading("Connect");
                    ui.label("SQL Server authentication");
                    ui.horizontal(|ui| {
                        ui.label("Server");
                        ui.text_edit_singleline(&mut self.settings.server);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Database");
                        ui.text_edit_singleline(&mut self.settings.database);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Username");
                        ui.text_edit_singleline(&mut self.settings.username);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Password");
                        ui.add(egui::TextEdit::singleline(&mut self.password).password(true));
                    });
                    if ui.add_enabled(!self.busy, egui::Button::new("Connect")).clicked() {
                        self.connect();
                    }
                });
                cols[1].group(|ui| {
                    ui.heading("Offline");
                    ui.label("Paste a few logs and test a regex without a database.");
                    if ui.button("Start offline").clicked() {
                        self.start_offline();
                    }
                    if ui.button("Load local draft").clicked() {
                        if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                            match catalog::load_local_draft(&path) {
                                Ok(draft) => {
                                    self.draft = draft;
                                    self.logs_text = self.draft.sample_logs.join("\n");
                                    self.screen = Screen::Work;
                                    self.tab = WorkTab::Rules;
                                    self.run_test();
                                }
                                Err(e) => self.error = e.to_string(),
                            }
                        }
                    }
                });
                cols[2].group(|ui| {
                    ui.heading("Community");
                    ui.label("Browse parsers and integration guides.");
                    ui.horizontal(|ui| {
                        ui.label("GitHub owner");
                        ui.text_edit_singleline(&mut self.settings.catalog_owner);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Repository");
                        ui.text_edit_singleline(&mut self.settings.catalog_repo);
                    });
                    if ui.button("Open local catalog").clicked() {
                        self.refresh_catalog(false);
                    }
                    if ui.button("Open GitHub catalog").clicked() {
                        let _ = save_settings(&self.settings);
                        self.refresh_catalog(true);
                    }
                });
            });
        });
    }

    fn ui_rules(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("rules")
            .resizable(true)
            .default_width(280.0)
            .show(ctx, |ui| {
                ui.heading("Rules");
                ui.text_edit_singleline(&mut self.rule_filter).on_hover_text("Filter by name");
                ui.text_edit_singleline(&mut self.source_filter).on_hover_text("Filter by log source type");
                ui.separator();
                if !self.connected {
                    ui.label("Offline drafts only. Connect to browse EMDB rules.");
                    if ui.button("Load sample parser").clicked() {
                        self.draft = sample_draft();
                        self.logs_text = self.draft.sample_logs.join("\n");
                        self.run_test();
                    }
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let filter = self.rule_filter.to_ascii_lowercase();
                    let source = self.source_filter.to_ascii_lowercase();
                    let mut clicked = None;
                    for rule in &self.rules {
                        if !filter.is_empty() && !rule.name.to_ascii_lowercase().contains(&filter) {
                            continue;
                        }
                        if !source.is_empty()
                            && !rule
                                .log_source_types
                                .iter()
                                .any(|s| s.to_ascii_lowercase().contains(&source))
                        {
                            continue;
                        }
                        let label = format!(
                            "{}  [{}] {}",
                            if rule.is_base_rule { "B" } else { "S" },
                            rule.status.as_str(),
                            rule.name
                        );
                        if ui
                            .selectable_label(self.selected_rule == Some(rule.id), label)
                            .clicked()
                        {
                            clicked = Some(rule.id);
                        }
                    }
                    if let Some(id) = clicked {
                        self.selected_rule = Some(id);
                        self.load_rule(id);
                    }
                });
            });

        egui::SidePanel::right("tags")
            .resizable(true)
            .default_width(240.0)
            .show(ctx, |ui| {
                ui.heading("Parse tags");
                ui.text_edit_singleline(&mut self.tag_filter);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let filter = self.tag_filter.to_ascii_lowercase();
                    for tag in PARSE_TAGS {
                        if !filter.is_empty()
                            && !tag.tag.contains(&filter)
                            && !tag.field.to_ascii_lowercase().contains(&filter)
                        {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            if ui.small_button(format!("<{}>", tag.tag)).clicked() {
                                self.draft.base_regex.push_str(&format!("<{}>", tag.tag));
                            }
                            ui.label(RichText::new(tag.field).small());
                        });
                    }
                });
            });

        egui::TopBottomPanel::bottom("tests")
            .resizable(true)
            .default_height(280.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Test logs");
                    if ui.button("Test").clicked() {
                        self.run_test();
                    }
                    if ui.button("Load logs").clicked() {
                        if let Some(path) = rfd::FileDialog::new().add_filter("Logs", &["log", "txt"]).pick_file() {
                            if let Ok(text) = std::fs::read_to_string(path) {
                                self.logs_text = text;
                            }
                        }
                    }
                    if ui.button("Clear logs").clicked() {
                        self.logs_text.clear();
                        self.results.clear();
                    }
                    ui.label("Timeout ms");
                    ui.add(egui::DragValue::new(&mut self.timeout_ms).range(50..=15000));
                    if ui.button("Save draft").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("JSON", &["json"])
                            .set_file_name("parser.json")
                            .save_file()
                        {
                            self.draft.sample_logs = split_logs(&self.logs_text);
                            if let Err(e) = catalog::save_local_draft(&path, &self.draft) {
                                self.error = e.to_string();
                            } else {
                                self.status = "Draft saved.".into();
                            }
                        }
                    }
                    if ui.button("Submit to catalog").clicked() {
                        self.show_submit = true;
                    }
                });
                ui.add(
                    egui::TextEdit::multiline(&mut self.logs_text)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .hint_text("One log message per line"),
                );
                egui::ScrollArea::both().show(ui, |ui| {
                    egui::Grid::new("results").striped(true).show(ui, |ui| {
                        ui.strong("Result");
                        ui.strong("Matched Rule");
                        ui.strong("Common Event");
                        ui.strong("Log Source Type");
                        ui.strong("LogMsg");
                        for (_, title) in RESULT_COLUMNS {
                            ui.strong(*title);
                        }
                        ui.end_row();
                        for row in &self.results {
                            let result = if row.timed_out {
                                "Timeout"
                            } else if row.matched {
                                "Match"
                            } else {
                                "No match"
                            };
                            ui.label(result);
                            ui.label(&row.matched_rule);
                            ui.label(&row.common_event);
                            ui.label(&row.log_source_type);
                            ui.label(shorten(&row.log_msg, 80));
                            for (key, _) in RESULT_COLUMNS {
                                ui.label(row.fields.get(key));
                            }
                            ui.end_row();
                        }
                    });
                });
                if let Some(row) = self.results.iter().find(|r| r.matched) {
                    let (pre, mid, post) = highlight_parts(&row.log_msg, row.match_start, row.match_end);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Match:");
                        ui.label(pre);
                        ui.label(RichText::new(mid).background_color(Color32::from_rgb(255, 236, 150)));
                        ui.label(post);
                    });
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Rule name");
                    ui.text_edit_singleline(&mut self.draft.name);
                    ui.label("Status");
                    egui::ComboBox::from_id_salt("status")
                        .selected_text(self.draft.status.as_str())
                        .show_ui(ui, |ui| {
                            for status in RuleStatus::all() {
                                ui.selectable_value(&mut self.draft.status, status, status.as_str());
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("Common event");
                    ui.text_edit_singleline(&mut self.draft.common_event);
                    ui.label("Log source type");
                    ui.text_edit_singleline(&mut self.draft.log_source_type);
                });
                ui.horizontal(|ui| {
                    ui.label("Vendor");
                    ui.text_edit_singleline(&mut self.draft.vendor);
                    ui.label("Author");
                    ui.text_edit_singleline(&mut self.draft.author);
                    ui.label("Version");
                    ui.text_edit_singleline(&mut self.draft.version);
                });
                ui.label("Brief description");
                ui.text_edit_multiline(&mut self.draft.description);
                ui.horizontal(|ui| {
                    ui.label("Base rule regular expression");
                    if ui.button("Assemble").clicked() {
                        self.draft.assembly_regex = assemble_regex(&self.draft.base_regex);
                    }
                    if ui.button("Copy regex").clicked() {
                        ui.ctx().copy_text(self.draft.base_regex.clone());
                    }
                });
                ui.add(
                    egui::TextEdit::multiline(&mut self.draft.base_regex)
                        .desired_rows(5)
                        .desired_width(f32::INFINITY)
                        .code_editor(),
                );
                ui.label("Assembly regular expression");
                ui.add(
                    egui::TextEdit::multiline(&mut self.draft.assembly_regex)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .code_editor(),
                );
                ui.label("Scratch pad");
                ui.add(
                    egui::TextEdit::multiline(&mut self.draft.scratch_pad)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                ui.separator();
                ui.horizontal(|ui| {
                    ui.heading("Sub-rules");
                    if ui.button("Add sub-rule").clicked() {
                        self.draft.sub_rules.push(SubRule::default());
                    }
                });
                let mut remove = None;
                for (i, sub) in self.draft.sub_rules.iter_mut().enumerate() {
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.label("Name");
                            ui.text_edit_singleline(&mut sub.name);
                            ui.label("Event");
                            ui.text_edit_singleline(&mut sub.common_event);
                            ui.checkbox(&mut sub.is_custom, "Custom");
                            if ui.button("Remove").clicked() {
                                remove = Some(i);
                            }
                        });
                        ui.horizontal(|ui| {
                            for tag in ["tag1", "tag2", "tag3", "vmid", "login"] {
                                ui.label(tag);
                                let mut value = sub.maps.get(tag).cloned().unwrap_or_default();
                                if ui.add(egui::TextEdit::singleline(&mut value).desired_width(80.0)).changed() {
                                    if value.trim().is_empty() {
                                        sub.maps.remove(tag);
                                    } else {
                                        sub.maps.insert(tag.to_string(), value);
                                    }
                                }
                            }
                        });
                    });
                }
                if let Some(i) = remove {
                    self.draft.sub_rules.remove(i);
                }
                if !self.guide_view.is_empty() {
                    ui.separator();
                    ui.heading("Integration guide");
                    ui.label(&self.guide_view);
                }
            });
        });
    }

    fn ui_community(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("catalog")
            .resizable(true)
            .default_width(320.0)
            .show(ctx, |ui| {
                ui.heading("Community parsers");
                ui.label(if self.catalog_online {
                    "Source: GitHub"
                } else {
                    "Source: local catalog"
                });
                ui.horizontal(|ui| {
                    ui.label("Owner");
                    ui.text_edit_singleline(&mut self.settings.catalog_owner);
                });
                ui.horizontal(|ui| {
                    ui.label("Repo");
                    ui.text_edit_singleline(&mut self.settings.catalog_repo);
                });
                ui.text_edit_singleline(&mut self.catalog_filter);
                if ui.button("Refresh local").clicked() {
                    self.refresh_catalog(false);
                }
                if ui.button("Refresh GitHub").clicked() {
                    let _ = save_settings(&self.settings);
                    self.refresh_catalog(true);
                }
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let filter = self.catalog_filter.to_ascii_lowercase();
                    for (i, entry) in self.catalog.parsers.iter().enumerate() {
                        let hay = format!(
                            "{} {} {} {}",
                            entry.title, entry.vendor, entry.log_source_type, entry.author
                        )
                        .to_ascii_lowercase();
                        if !filter.is_empty() && !hay.contains(&filter) {
                            continue;
                        }
                        let label = format!("{}  ({})", entry.title, entry.author);
                        if ui.selectable_label(self.selected_catalog == Some(i), label).clicked() {
                            self.selected_catalog = Some(i);
                        }
                    }
                });
                if ui.button("Download selected").clicked() {
                    self.download_selected();
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(&self.catalog.name);
            if let Some(idx) = self.selected_catalog {
                if let Some(entry) = self.catalog.parsers.get(idx) {
                    ui.label(format!("Title: {}", entry.title));
                    ui.label(format!("Author: {}", entry.author));
                    ui.label(format!("Vendor: {}", entry.vendor));
                    ui.label(format!("Log source type: {}", entry.log_source_type));
                    ui.label(format!("Version: {}", entry.version));
                    ui.label(format!("Path: {}", entry.path));
                }
            } else {
                ui.label("Select a parser to view details, then download it into the editor.");
            }
            if !self.guide_view.is_empty() {
                ui.separator();
                ui.heading("Integration guide");
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.label(&self.guide_view);
                });
            }
        });
    }

    fn ui_submit(&mut self, ctx: &egui::Context) {
        egui::Window::new("Submit parser")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Opens a pull request against the community catalog. The parser is attributed to your GitHub username.");
                ui.horizontal(|ui| {
                    ui.label("GitHub username");
                    ui.text_edit_singleline(&mut self.settings.github_username);
                });
                ui.horizontal(|ui| {
                    ui.label("Catalog owner");
                    ui.text_edit_singleline(&mut self.settings.catalog_owner);
                });
                ui.horizontal(|ui| {
                    ui.label("Token");
                    ui.add(egui::TextEdit::singleline(&mut self.github_token).password(true));
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.busy, egui::Button::new("Open pull request")).clicked() {
                        let _ = save_settings(&self.settings);
                        self.submit_draft();
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_submit = false;
                    }
                });
            });
    }
}

fn split_logs(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}...", text.chars().take(max).collect::<String>())
    }
}

#[allow(dead_code)]
fn _entry_label(entry: &CatalogEntry) -> String {
    entry.title.clone()
}
