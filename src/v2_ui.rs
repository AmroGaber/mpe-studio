use super::*;

const PALETTE: [Color32; 8] = [
    Color32::from_rgb(204, 229, 255),
    Color32::from_rgb(229, 216, 250),
    Color32::from_rgb(255, 224, 181),
    Color32::from_rgb(205, 238, 221),
    Color32::from_rgb(255, 214, 223),
    Color32::from_rgb(255, 240, 173),
    Color32::from_rgb(204, 237, 240),
    Color32::from_rgb(226, 232, 190),
];

fn color_for(name: &str, captures: &[testing::Capture]) -> Color32 {
    let mut unique: Vec<&str> = Vec::new();
    for c in captures {
        if !unique.contains(&c.name.as_str()) { unique.push(&c.name); }
    }
    if let Some(i) = unique.iter().position(|n| n.eq_ignore_ascii_case(name)) {
        PALETTE[i % PALETTE.len()]
    } else {
        let h = name.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
        PALETTE[h % PALETTE.len()]
    }
}

fn format(color: Color32, bg: Color32) -> TextFormat {
    TextFormat {
        font_id: FontId::monospace(14.0),
        color,
        background: bg,
        ..Default::default()
    }
}

fn regex_job(text: &str, width: f32, captures: &[testing::Capture], highlight: Option<&str>) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (start, c) = chars[i];
        let mut end_i = i + 1;
        let mut fmt = format(Color32::from_rgb(30, 30, 30), Color32::TRANSPARENT);
        if c == '\\' {
            if end_i < chars.len() { end_i += 1; }
            fmt.color = Color32::from_rgb(0, 115, 65);
        } else if c == '<' || (c == '(' && chars.get(i + 1).map(|x| x.1) == Some('?')
            && chars.get(i + 2).map(|x| x.1) == Some('<')) {
            let named = c == '(';
            let begin = if named { i + 3 } else { i + 1 };
            let mut j = begin;
            while j < chars.len() && (chars[j].1.is_ascii_alphanumeric() || chars[j].1 == '_' || chars[j].1 == '.') {
                j += 1;
            }
            if j < chars.len() && j > begin && chars[j].1 == '>' {
                let name: String = chars[begin..j].iter().map(|x| x.1).collect();
                let last = name.rsplit('.').next().unwrap_or(&name);
                end_i = j + 1;
                fmt.color = Color32::from_rgb(7, 75, 150);
                fmt.background = color_for(last, captures);
                if highlight.map(|h| name.split('.').any(|p| p.eq_ignore_ascii_case(h))).unwrap_or(false) {
                    fmt.underline = egui::Stroke::new(2.0_f32, Color32::from_rgb(20, 20, 20));
                }
            } else {
                fmt.color = Color32::from_rgb(120, 45, 170);
            }
        } else if "()[]{}|?*+^$.".contains(c) {
            fmt.color = Color32::from_rgb(120, 45, 170);
        }
        let end = chars.get(end_i).map(|x| x.0).unwrap_or(text.len());
        job.append(&text[start..end], 0.0, fmt);
        i = end_i;
    }
    job
}

fn log_job(text: &str, row: &ResultRow, width: f32, highlight: Option<&str>) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width.max(50.0);
    let valid = |i: usize| i <= text.len() && text.is_char_boundary(i);
    let mut bounds = vec![0, text.len()];
    for c in &row.captures {
        if valid(c.start) && valid(c.end) {
            bounds.push(c.start);
            bounds.push(c.end);
        }
    }
    if let (Some(a), Some(b)) = (row.start, row.end) {
        if valid(a) && valid(b) { bounds.push(a); bounds.push(b); }
    }
    bounds.sort_unstable();
    bounds.dedup();
    for pair in bounds.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let cap = row.captures.iter()
            .filter(|c| c.start <= a && c.end >= b && c.end > c.start)
            .min_by_key(|c| c.end - c.start);
        let mut fmt = format(Color32::from_rgb(30, 30, 30), Color32::TRANSPARENT);
        if let Some(c) = cap {
            fmt.background = color_for(&c.name, &row.captures);
            if highlight.map(|h| h.eq_ignore_ascii_case(&c.name)).unwrap_or(false) {
                fmt.underline = egui::Stroke::new(2.0_f32, Color32::BLACK);
            }
        } else if matches!((row.start, row.end), (Some(s), Some(e)) if s <= a && e >= b) {
            fmt.background = Color32::from_rgb(238, 238, 238);
        }
        job.append(&text[a..b], 0.0, fmt);
    }
    job
}

fn one_line(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().take(300) {
        match c {
            '\r' => {}
            '\n' => out.push_str(" ↵ "),
            '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

pub(super) fn cell(ui: &mut egui::Ui, text: &str, width: f32, selected: bool, header: bool, color: Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 25.0), Sense::click());
    let bg = if header {
        Color32::from_rgb(232, 236, 240)
    } else if selected {
        Color32::from_rgb(210, 231, 248)
    } else {
        Color32::WHITE
    };
    ui.painter().rect_filled(rect, 0.0, bg);
    ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(0.5_f32, Color32::from_rgb(210, 210, 210)), egui::StrokeKind::Inside);
    let galley = ui.painter().layout_no_wrap(one_line(text), FontId::proportional(13.0), color);
    ui.painter().with_clip_rect(rect.shrink(2.0).intersect(ui.clip_rect()))
        .galley(egui::pos2(rect.left() + 5.0, rect.center().y - galley.size().y / 2.0), galley, color);
    if !header && text.chars().count() > 25 {
        response.on_hover_text(text.chars().take(2000).collect::<String>())
    } else {
        response
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    egui::Frame::new()
        .fill(Color32::from_rgb(220, 230, 240))
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).strong().color(Color32::from_rgb(24, 52, 79)));
        });
}

pub(super) fn event_picker(ui: &mut egui::Ui, id: &str, value: &mut Option<i32>, filter: &mut String,
                events: &[mpe_studio::model::CommonEvent], enabled: bool) -> bool {
    let mut changed = false;
    let current = value.map(|v| {
        events.iter().find(|e| e.id == v).map(|e| e.name.clone()).unwrap_or_else(|| format!("Event {v}"))
    }).unwrap_or_else(|| "Select Common Event".into());
    ui.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt(id)
            .selected_text(current)
            .width(320.0)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                ui.add(egui::TextEdit::singleline(filter).hint_text("Filter common events"));
                let f = filter.to_lowercase();
                let matches: Vec<_> = events.iter()
                    .filter(|e| f.is_empty() || e.name.to_lowercase().contains(&f) || e.id.to_string() == f)
                    .take(200).collect();
                egui::ScrollArea::vertical().id_salt((id, "events")).max_height(260.0).show(ui, |ui| {
                    for e in matches {
                        if ui.selectable_label(*value == Some(e.id), &e.name).clicked() {
                            *value = Some(e.id);
                            changed = true;
                            ui.close_menu();
                        }
                    }
                });
            });
    });
    changed
}

fn percent(n: usize, total: usize) -> String {
    if total == 0 { "N/A".into() } else { format!("{:.2}%", n as f64 * 100.0 / total as f64) }
}

#[derive(Default)]
struct Actions {
    import_llx: bool,
    import_manual: bool,
    import_text: bool,
    run: bool,
}

impl Studio {
    pub(super) fn workspace_ui(&mut self, ui: &mut egui::Ui, tab: usize) {
        let locked = self.test.is_some() || self.busy;
        let readonly = tab == 1 && !self.ws[tab].rule.is_custom();
        let mut actions = Actions::default();
        let mut load_db = false;

        if tab == 1 {
            if let Some(source) = self.ws[tab].multi {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Multiple-rule mode: {}", self.source_name(source))).strong());
                    ui.label("Tests all Production and Test rules for this log source type, custom rules first.");
                    if ui.add_enabled(!locked, egui::Button::new("Return to Single Rule")).clicked() {
                        self.ws[tab].multi = None;
                        self.ws[tab].reset_results();
                    }
                });
                if self.dirty() {
                    ui.colored_label(Color32::from_rgb(150, 90, 0), "Multiple-rule testing uses saved database rules. The current rule has unsaved changes.");
                }
            }
        }

        let w = &mut self.ws[tab];
        section(ui, "Base-rule Regular Expression");
        ui.horizontal(|ui| {
            if tab == 1 {
                let name = if w.rule.name.is_empty() { "New Rule" } else { &w.rule.name };
                ui.label(RichText::new(name).strong());
                if readonly { ui.label("System rule - read only"); }
                if ui.small_button(if self.show_details { "Hide Rule Details" } else { "Rule Details" }).clicked() {
                    self.show_details = !self.show_details;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!locked, egui::Button::new("Load from Database")).clicked() {
                        load_db = true;
                    }
                });
            } else {
                ui.label("Write a regular expression");
            }
        });

        let captures = active_result(w).map(|r| r.captures.clone()).unwrap_or_default();
        let highlight = w.highlight.clone();
        let mut layouter = |ui: &egui::Ui, text: &str, width: f32| {
            let job = regex_job(text, width, &captures, highlight.as_deref());
            ui.fonts(|f| f.layout_job(job))
        };
        let mut changed = false;
        egui::ScrollArea::vertical().id_salt(("regex", tab)).max_height(112.0).show(ui, |ui| {
            let response = ui.add(
                egui::TextEdit::multiline(&mut w.rule.regex)
                    .id_salt(("regex-edit", tab))
                    .code_editor()
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .interactive(!readonly && !locked)
                    .hint_text(r"Enter a LogRhythm regular expression, for example: src=<sip> user=<login>")
                    .layouter(&mut layouter),
            );
            changed |= response.changed();
        });
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!readonly && !locked, |ui| {
                changed |= ui.checkbox(&mut w.rule.ignore_case, "Ignore case").changed();
                changed |= ui.checkbox(&mut w.rule.multiline, "Multiline").changed();
                ui.menu_button("Insert Tag", |ui| {
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for t in mpe_studio::tags::PARSE_TAGS {
                            if ui.button(format!("<{}>  {}", t.tag, t.field)).clicked() {
                                w.rule.regex.push_str(&format!("<{}>", t.tag));
                                changed = true;
                                ui.close_menu();
                            }
                        }
                    });
                });
            });
            if ui.button("Copy Regex").clicked() {
                ui.ctx().copy_text(w.rule.regex.clone());
            }
            if let Some(err) = &w.validation {
                ui.colored_label(Color32::from_rgb(180, 30, 30), err);
            } else if !w.rule.regex.trim().is_empty() && w.changed.is_none() {
                ui.colored_label(Color32::from_rgb(18, 107, 50), "Valid regular expression");
            }
        });
        if changed { w.invalidate(); }

        if tab == 1 && self.show_details {
            egui::CollapsingHeader::new("Rule Details")
                .id_salt("details-panel")
                .default_open(true)
                .show(ui, |ui| {
                    let mut edited = false;
                    ui.add_enabled_ui(!readonly && !locked, |ui| {
                        edited |= details(ui, &mut self.ws[1].rule, &self.info, &mut self.event_filter,
                                          &mut self.source_filter, &mut self.source_selected_only, "inline");
                    });
                    if edited { self.ws[1].invalidate(); }
                });
        }

        let w = &mut self.ws[tab];
        ui.add_space(3.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!locked, |ui| {
                if ui.add(egui::Button::new(RichText::new("Test All").color(Color32::WHITE))
                    .fill(Color32::from_rgb(23, 105, 170))).clicked() {
                    actions.run = true;
                }
                ui.checkbox(&mut w.display, "Display Results");
                ui.label("Rule Evaluation Timeout");
                ui.add(egui::DragValue::new(&mut w.timeout).range(1..=60000).suffix(" ms"));
                ui.separator();
                if ui.button("Import LLX").clicked() { actions.import_llx = true; }
                if ui.button("Import Logs Manually").clicked() { actions.import_manual = true; }
                ui.menu_button("More Import Options", |ui| {
                    if ui.button("Import Text File").clicked() {
                        actions.import_text = true;
                        ui.close_menu();
                    }
                });
                if ui.add_enabled(!w.selected.is_empty(), egui::Button::new("Clear Selected Test Messages")).clicked() {
                    w.clear_selected();
                }
                if ui.add_enabled(!w.logs.is_empty(), egui::Button::new("Clear All Test Messages")).clicked() {
                    w.clear_all();
                }
            });
        });

        ui.horizontal(|ui| {
            ui.label(format!("{} logs", w.logs.len()));
            if w.stale {
                ui.colored_label(Color32::from_rgb(150, 90, 0), "The rule changed since the last test. Click Test All to refresh.");
            }
            if w.result.is_some() {
                egui::ComboBox::from_id_salt(("result-filter", tab))
                    .selected_text(["All results", "Match", "No Match", "Timeout", "Error"][w.filter])
                    .show_ui(ui, |ui| {
                        for (i, label) in ["All results", "Match", "No Match", "Timeout", "Error"].iter().enumerate() {
                            ui.selectable_value(&mut w.filter, i, *label);
                        }
                    });
                if ui.button("Show Test Summary").clicked() { w.popup = true; }
            }
            ui.label(RichText::new("Right-click the grid to import logs.").weak());
        });

        let sub_height = if tab == 1 { 175.0 } else { 0.0 };
        let available = (ui.available_height() - sub_height).max(240.0);
        let grid_height = (available * 0.43).max(100.0);
        let detail_height = (available - grid_height - 12.0).max(120.0);

        if w.display {
            result_grid(ui, w, tab, grid_height, locked, &mut actions);
        } else {
            ui.label("Results are hidden. Select Display Results to show the grid.");
        }

        ui.add_space(4.0);
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), detail_height),
            egui::Layout::left_to_right(egui::Align::Min),
            |ui| {
                let width = ui.available_width();
                ui.allocate_ui_with_layout(Vec2::new(width * 0.59, detail_height), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(width * 0.59);
                    section(ui, "Selected Log - Parsing Details");
                    egui::ScrollArea::vertical().id_salt(("selected-log", tab))
                        .max_height((detail_height - 30.0).max(60.0))
                        .auto_shrink([false, false]).show(ui, |ui| {
                            let Some(log) = w.active.and_then(|i| w.logs.get(i)) else {
                                ui.label("Import or select a log to inspect its parsing.");
                                return;
                            };
                            if let Some(row) = active_result(w).cloned() {
                                ui.horizontal_wrapped(|ui| {
                                    let (label, color) = result_label(&row);
                                    ui.colored_label(color, RichText::new(label).strong());
                                    if !row.matched_rule.is_empty() {
                                        ui.label(format!("Matched rule: {}", row.matched_rule));
                                    }
                                    if !row.common_event.is_empty() {
                                        ui.label(format!("Common Event: {}", row.common_event));
                                    }
                                });
                                let job = log_job(&log.message, &row, ui.available_width() - 8.0, w.highlight.as_deref());
                                let galley = ui.fonts(|f| f.layout_job(job));
                                let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
                                ui.painter().galley(rect.min, galley.clone(), Color32::BLACK);
                                if response.clicked() {
                                    if let Some(pos) = response.interact_pointer_pos() {
                                        let cursor = galley.cursor_from_pos(pos - rect.min);
                                        let byte = log.message.char_indices().nth(cursor.ccursor.index)
                                            .map(|x| x.0).unwrap_or(log.message.len());
                                        w.highlight = row.captures.iter()
                                            .filter(|c| c.start <= byte && c.end > byte)
                                            .min_by_key(|c| c.end - c.start)
                                            .map(|c| c.name.clone());
                                    }
                                }
                                response.context_menu(|ui| {
                                    if ui.button("Copy Log").clicked() {
                                        ui.ctx().copy_text(log.message.clone());
                                        ui.close_menu();
                                    }
                                });
                                if let Some(e) = &row.error {
                                    ui.colored_label(Color32::from_rgb(180, 30, 30), e);
                                }
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    let mut seen = BTreeSet::new();
                                    for c in &row.captures {
                                        if seen.insert(c.name.clone()) {
                                            let b = egui::Button::new(RichText::new(&c.name).monospace().color(Color32::BLACK))
                                                .fill(color_for(&c.name, &row.captures));
                                            if ui.add(b).clicked() { w.highlight = Some(c.name.clone()); }
                                        }
                                    }
                                });
                                if let Some(h) = &w.highlight {
                                    let default = mpe_studio::tags::default_regex_for(h);
                                    ui.label(RichText::new(format!("Selected tag: {h}    Default LogRhythm pattern: {default}")).weak());
                                }
                            } else {
                                ui.add(egui::Label::new(RichText::new(&log.message).monospace()).selectable(true));
                            }
                        });
                });
                ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), detail_height), egui::Layout::top_down(egui::Align::Min), |ui| {
                    section(ui, "Captured Fields");
                    egui::ScrollArea::both().id_salt(("captures", tab))
                        .max_height((detail_height - 30.0).max(60.0))
                        .auto_shrink([false, false]).show(ui, |ui| {
                            let row = active_result(w).cloned();
                            let log = w.active.and_then(|i| self_log(&w.logs, i)).unwrap_or("");
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            let value_width = (ui.available_width() - 250.0).max(120.0);
                            ui.horizontal(|ui| {
                                cell(ui, "Tag", 130.0, false, true, Color32::BLACK);
                                cell(ui, "Value", value_width, false, true, Color32::BLACK);
                                cell(ui, "Start", 55.0, false, true, Color32::BLACK);
                                cell(ui, "End", 55.0, false, true, Color32::BLACK);
                            });
                            if let Some(row) = row {
                                for c in &row.captures {
                                    ui.horizontal(|ui| {
                                        let selected = w.highlight.as_deref() == Some(c.name.as_str());
                                        let r = cell(ui, &c.name, 130.0, selected, false, Color32::BLACK);
                                        ui.painter().rect_filled(r.rect.shrink(1.0), 0.0, color_for(&c.name, &row.captures));
                                        let g = ui.painter().layout_no_wrap(c.name.clone(), FontId::proportional(13.0), Color32::BLACK);
                                        ui.painter().with_clip_rect(r.rect.intersect(ui.clip_rect()))
                                            .galley(egui::pos2(r.rect.left() + 5.0, r.rect.center().y - g.size().y / 2.0), g, Color32::BLACK);
                                        let v = cell(ui, &c.value, value_width, selected, false, Color32::BLACK);
                                        let start = log.get(..c.start).map(|s| s.chars().count()).unwrap_or(c.start);
                                        let end = log.get(..c.end).map(|s| s.chars().count()).unwrap_or(c.end);
                                        cell(ui, &start.to_string(), 55.0, selected, false, Color32::BLACK);
                                        cell(ui, &end.to_string(), 55.0, selected, false, Color32::BLACK);
                                        if r.clicked() || v.clicked() {
                                            w.highlight = Some(c.name.clone());
                                        }
                                    });
                                }
                            }
                        });
                });
            },
        );

        if tab == 1 {
            ui.add_space(4.0);
            self.subrules_ui(ui);
        }
        if load_db {
            if self.connection.is_some() { self.show_browser = true; }
            else { self.show_connect = true; }
        }
        if actions.import_llx { self.import_llx(tab); }
        if actions.import_text { self.import_text(tab); }
        if actions.import_manual {
            self.manual = Some(tab);
            self.manual_text.clear();
            self.manual_multiline = false;
        }
        if actions.run { self.run_tests(tab); }
    }

    fn subrules_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "Sub-Rules");
        let locked = self.busy || self.test.is_some();
        let w = &mut self.ws[1];
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!locked, |ui| {
                if ui.button("Add Sub-Rule").clicked() {
                    let order = w.rule.subrules.iter().map(|s| s.sort_order).max().unwrap_or(0) + 1;
                    self.sub_editor = Some(SubEditor {
                        index: None,
                        sub: DbSubRule {
                            name: "New Sub-Rule".into(),
                            common_event_id: w.rule.common_event_id,
                            status: RuleStatus::Development,
                            sort_order: order,
                            ..Default::default()
                        },
                        new_field: "vmid".into(),
                        event_filter: String::new(),
                        error: String::new(),
                    });
                }
                let selected = self.sub_selected.filter(|i| *i < w.rule.subrules.len());
                if ui.add_enabled(selected.is_some(), egui::Button::new("Edit")).clicked() {
                    let i = selected.unwrap();
                    self.sub_editor = Some(SubEditor {
                        index: Some(i),
                        sub: w.rule.subrules[i].clone(),
                        new_field: "vmid".into(),
                        event_filter: String::new(),
                        error: String::new(),
                    });
                }
                if ui.add_enabled(selected.is_some(), egui::Button::new("Clone")).clicked() {
                    let mut s = w.rule.subrules[selected.unwrap()].clone();
                    s.id = None;
                    s.name = format!("{} Copy", s.name.chars().take(45).collect::<String>());
                    s.sort_order = w.rule.subrules.iter().map(|s| s.sort_order).max().unwrap_or(0) + 1;
                    self.sub_editor = Some(SubEditor {
                        index: None, sub: s, new_field: "vmid".into(),
                        event_filter: String::new(), error: String::new(),
                    });
                }
                let editable = selected.map(|i| w.rule.subrules[i].is_custom()).unwrap_or(false);
                if ui.add_enabled(editable, egui::Button::new("Remove")).clicked() {
                    w.rule.subrules.remove(selected.unwrap());
                    self.sub_selected = None;
                    changed = true;
                }
                for (label, delta) in [("Move Up", -1isize), ("Move Down", 1isize)] {
                    let target = selected.and_then(|i| {
                        let j = i as isize + delta;
                        if j >= 0 && (j as usize) < w.rule.subrules.len() { Some(j as usize) } else { None }
                    });
                    let can = editable && target.map(|j| w.rule.subrules[j].is_custom()).unwrap_or(false);
                    if ui.add_enabled(can, egui::Button::new(label)).clicked() {
                        let i = selected.unwrap();
                        let j = target.unwrap();
                        let a = w.rule.subrules[i].sort_order;
                        let b = w.rule.subrules[j].sort_order;
                        if a == b {
                            for (k, s) in w.rule.subrules.iter_mut().enumerate() {
                                if s.is_custom() { s.sort_order = (k as i32 + 1) * 10; }
                            }
                        }
                        let a2 = w.rule.subrules[i].sort_order;
                        let b2 = w.rule.subrules[j].sort_order;
                        w.rule.subrules[i].sort_order = b2;
                        w.rule.subrules[j].sort_order = a2;
                        w.rule.subrules.swap(i, j);
                        self.sub_selected = Some(j);
                        changed = true;
                    }
                }
            });
            ui.label(format!("{} sub-rules", w.rule.subrules.len()));
        });
        if changed { w.invalidate(); }

        let active_sub = active_result(w).and_then(|r| r.subrule_id);
        egui::ScrollArea::both().id_salt("subrules-grid").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let cols = [
                ("SortOrder", 80.0), ("MPERuleID", 110.0), ("Name", 300.0),
                ("CommonEvent", 260.0), ("Type", 80.0), ("RuleStatus", 100.0),
                ("Mapping", 600.0),
            ];
            ui.horizontal(|ui| {
                for (name, width) in cols { cell(ui, name, width, false, true, Color32::BLACK); }
            });
            let count = w.rule.subrules.len();
            let mut render = |ui: &mut egui::Ui, range: std::ops::Range<usize>| {
                for i in range {
                    let s = &w.rule.subrules[i];
                    let event = s.common_event_id.and_then(|id| self.events.get(&id)).cloned().unwrap_or_default();
                    let mapping = s.maps.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("   ");
                    let values = [
                        s.sort_order.to_string(),
                        s.id.map(|id| id.to_string()).unwrap_or_else(|| "New".into()),
                        s.name.clone(), event,
                        if s.is_custom() { "Custom".into() } else { "System".into() },
                        s.status.as_str().into(), mapping,
                    ];
                    let selected = self.sub_selected == Some(i) || (s.id.is_some() && s.id == active_sub);
                    ui.horizontal(|ui| {
                        for (v, (_, width)) in values.iter().zip(cols.iter()) {
                            let r = cell(ui, v, *width, selected, false, Color32::BLACK);
                            if r.clicked() { self.sub_selected = Some(i); }
                            if r.double_clicked() && !locked {
                                self.sub_editor = Some(SubEditor {
                                    index: Some(i), sub: s.clone(), new_field: "vmid".into(),
                                    event_filter: String::new(), error: String::new(),
                                });
                            }
                        }
                    });
                }
            };
            if count <= 100 {
                render(ui, 0..count);
            } else {
                egui::ScrollArea::vertical().id_salt("subrules-virtual").show_rows(ui, 25.0, count, |ui, range| render(ui, range));
            }
        });
    }
}

fn self_log(logs: &[ImportedLog], i: usize) -> Option<&str> {
    logs.get(i).map(|l| l.message.as_str())
}

fn active_result(w: &Workspace) -> Option<&ResultRow> {
    if let Some(p) = &w.preview { return Some(p); }
    w.active.and_then(|i| w.result.as_ref().and_then(|r| r.rows.get(i)))
}

fn result_label(r: &ResultRow) -> (&'static str, Color32) {
    if r.timed_out { ("Timeout", Color32::from_rgb(160, 90, 0)) }
    else if r.matched { ("Match", Color32::from_rgb(18, 107, 50)) }
    else if r.error.is_some() && r.start.is_none() { ("Error", Color32::from_rgb(180, 30, 30)) }
    else { ("No Match", Color32::from_rgb(180, 30, 30)) }
}

fn result_grid(ui: &mut egui::Ui, w: &mut Workspace, tab: usize, height: f32, locked: bool, actions: &mut Actions) {
    let mut extra: Vec<String> = Vec::new();
    if let Some(res) = &w.result {
        let mut seen = BTreeSet::new();
        for row in res.rows.iter().take(200).chain(w.active.and_then(|i| res.rows.get(i))) {
            for c in &row.captures {
                if seen.insert(c.name.clone()) { extra.push(c.name.clone()); }
            }
        }
    }
    let mut cols: Vec<(String, f32)> = vec![
        ("#".into(), 55.0),
        ("TestResult".into(), 90.0),
        ("MatchedRule".into(), 210.0),
        ("CommonEvent".into(), 190.0),
        ("LogSourceType".into(), 190.0),
        ("LogMsg".into(), 480.0),
    ];
    for e in &extra { cols.push((e.clone(), 120.0)); }

    let indices: Vec<usize> = (0..w.logs.len()).filter(|&i| {
        if w.filter == 0 { return true; }
        let Some(r) = w.result.as_ref().and_then(|r| r.rows.get(i)) else { return false; };
        match w.filter {
            1 => r.matched && !r.timed_out,
            2 => !r.matched && !r.timed_out,
            3 => r.timed_out,
            4 => r.error.is_some(),
            _ => true,
        }
    }).collect();

    let mut clicked: Option<(usize, bool, bool)> = None;
    let modifiers = ui.input(|i| i.modifiers);
    let background_rect = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), height));
    let bg = ui.interact(background_rect, ui.id().with(("grid-background", tab)), Sense::click());
    ui.allocate_ui(Vec2::new(ui.available_width(), height), |ui| {
        egui::ScrollArea::horizontal().id_salt(("grid-h", tab)).auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.horizontal(|ui| {
                    for (name, width) in &cols { cell(ui, name, *width, false, true, Color32::BLACK); }
                });
                egui::ScrollArea::vertical().id_salt(("grid-v", tab))
                    .max_height((height - 28.0).max(50.0))
                    .auto_shrink([false, false])
                    .show_rows(ui, 25.0, indices.len(), |ui, range| {
                        for pos in range {
                            let i = indices[pos];
                            let log = &w.logs[i];
                            let row = w.result.as_ref().and_then(|r| r.rows.get(i));
                            let selected = w.selected.contains(&i) || (w.selected.is_empty() && w.active == Some(i));
                            ui.horizontal(|ui| {
                                for (ci, (_, width)) in cols.iter().enumerate() {
                                    let mut color = Color32::BLACK;
                                    let text = match ci {
                                        0 => (i + 1).to_string(),
                                        1 => row.map(|r| { let (l, c) = result_label(r); color = c; l.to_string() }).unwrap_or_default(),
                                        2 => row.map(|r| r.matched_rule.clone()).unwrap_or_default(),
                                        3 => row.map(|r| r.common_event.clone()).unwrap_or_default(),
                                        4 => row.map(|r| r.source_type.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| log.source_type.clone()),
                                        5 => log.message.chars().take(300).collect(),
                                        _ => row.map(|r| r.field(&extra[ci - 6]).to_string()).unwrap_or_default(),
                                    };
                                    let r = cell(ui, &text, *width, selected, false, color);
                                    if r.clicked() { clicked = Some((i, modifiers.ctrl || modifiers.command, modifiers.shift)); }
                                    if r.secondary_clicked() && !w.selected.contains(&i) {
                                        clicked = Some((i, false, false));
                                    }
                                    r.context_menu(|ui| {
                                        import_menu(ui, actions, locked);
                                        if ui.button("Copy Log").clicked() {
                                            ui.ctx().copy_text(log.message.clone());
                                            ui.close_menu();
                                        }
                                    });
                                }
                            });
                        }
                    });
            });
        });
    });
    bg.context_menu(|ui| import_menu(ui, actions, locked));

    if let Some((i, ctrl, shift)) = clicked {
        if shift {
            let anchor = w.active.unwrap_or(i);
            for j in anchor.min(i)..=anchor.max(i) { w.selected.insert(j); }
        } else if ctrl {
            if !w.selected.remove(&i) { w.selected.insert(i); }
        } else {
            w.selected.clear();
            w.selected.insert(i);
        }
        w.active = Some(i);
        w.preview = None;
        w.generation += 1;
        if w.stale || w.result.is_none() { w.changed = Some(Instant::now()); }
    }
}

fn import_menu(ui: &mut egui::Ui, actions: &mut Actions, locked: bool) {
    ui.add_enabled_ui(!locked, |ui| {
        if ui.button("Import Logs Manually").clicked() { actions.import_manual = true; ui.close_menu(); }
        if ui.button("Import LLX File").clicked() { actions.import_llx = true; ui.close_menu(); }
        if ui.button("Import Text File").clicked() { actions.import_text = true; ui.close_menu(); }
    });
}

pub(super) fn details(ui: &mut egui::Ui, rule: &mut DbRule, info: &DbInfo, event_filter: &mut String,
           source_filter: &mut String, selected_only: &mut bool, id: &str) -> bool {
    let mut changed = false;
    egui::Grid::new((id, "rule-details")).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label("Rule Name");
        changed |= ui.add(egui::TextEdit::singleline(&mut rule.name).desired_width(420.0).char_limit(50)).changed();
        ui.end_row();
        ui.label("Common Event");
        changed |= event_picker(ui, &format!("{id}-event"), &mut rule.common_event_id, event_filter, &info.events, true);
        ui.end_row();
        ui.label("Rule Status");
        ui.horizontal(|ui| {
            for s in RuleStatus::all() {
                changed |= ui.radio_value(&mut rule.status, s, s.as_str()).changed();
            }
        });
        ui.end_row();
        ui.label("Brief Description");
        changed |= ui.add(egui::TextEdit::multiline(&mut rule.description).desired_rows(2).desired_width(420.0)).changed();
        ui.end_row();
        ui.label("Log Message Source Types");
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(source_filter).hint_text("Filter by name"));
                ui.checkbox(selected_only, "Selected only");
                ui.label(format!("{} selected", rule.sources.len()));
            });
            let f = source_filter.to_lowercase();
            egui::ScrollArea::vertical().id_salt((id, "sources")).max_height(180.0).show(ui, |ui| {
                for system in [true, false] {
                    ui.label(RichText::new(if system { "System Log Source Types" } else { "Custom Log Source Types" }).strong());
                    for s in info.sources.iter().filter(|s| s.is_system == system) {
                        let mut checked = rule.sources.contains(&s.id);
                        if *selected_only && !checked { continue; }
                        if !f.is_empty() && !s.name.to_lowercase().contains(&f) { continue; }
                        if ui.checkbox(&mut checked, &s.name).changed() {
                            if checked { rule.sources.push(s.id); }
                            else { rule.sources.retain(|x| *x != s.id); }
                            rule.sources.sort_unstable();
                            changed = true;
                        }
                    }
                }
            });
        });
        ui.end_row();
    });
    changed
}

pub fn summary_window(ctx: &egui::Context, w: &mut Workspace, title: &str) {
    let Some(result) = &w.result else { return; };
    let s: &Summary = &result.summary;
    let mut open = w.popup;
    let mut close = false;
    egui::Window::new("Rule Builder Test Results")
        .id(egui::Id::new(("summary", title)))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(650.0)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(RichText::new(title).strong());
            if s.cancelled { ui.colored_label(Color32::from_rgb(150, 90, 0), "The test was cancelled."); }
            let timeout_pct = if s.timed_out == 0 { "N/A".into() } else { percent(s.timed_out, s.processed) };
            let rows = vec![
                ("Total Processing Time:", format!("{:.3} (seconds)", s.total_time.as_secs_f64())),
                ("Total Logs Processed:", s.processed.to_string()),
                ("Total Logs Matching Rule:", s.matched.to_string()),
                ("Total Logs Matching Rule %:", percent(s.matched, s.processed)),
                ("Total Logs NOT Matching Rule:", s.unmatched.to_string()),
                ("Total Logs NOT Matching Rule %:", percent(s.unmatched, s.processed)),
                ("Total Logs Timed Out:", s.timed_out.to_string()),
                ("Total Logs Timed Out %:", timeout_pct),
                ("Regex Average Logs/Second (total):", Summary::rate(s.regex_counts[0], s.regex_time[0])),
                ("Regex Average Logs/Second (matches):", Summary::rate(s.regex_counts[1], s.regex_time[1])),
                ("Regex Average Logs/Second (non-matches):", Summary::rate(s.regex_counts[2], s.regex_time[2])),
                ("Rule Average Logs/Second (total):", Summary::rate(s.processed, s.rule_time[0])),
                ("Rule Average Logs/Second (matches):", Summary::rate(s.matched, s.rule_time[1])),
                ("Rule Average Logs/Second (non-matches):", Summary::rate(s.unmatched, s.rule_time[2])),
            ];
            egui::Frame::new().fill(Color32::WHITE).inner_margin(8.0).show(ui, |ui| {
                egui::Grid::new("summary-grid").spacing([24.0, 5.0]).show(ui, |ui| {
                    for (k, v) in rows {
                        ui.monospace(k);
                        ui.monospace(v);
                        ui.end_row();
                    }
                });
            });
            if s.errors > 0 {
                ui.colored_label(Color32::from_rgb(180, 30, 30), format!("{} logs reported errors. Select a log to see details.", s.errors));
            }
            if w.multi.is_some() && !s.per_rule.is_empty() {
                ui.separator();
                ui.label(RichText::new("Matches by Rule").strong());
                egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                    egui::Grid::new("per-rule-summary").striped(true).show(ui, |ui| {
                        for (name, count) in &s.per_rule {
                            ui.label(name);
                            ui.label(count.to_string());
                            ui.end_row();
                        }
                    });
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() { close = true; }
            });
        });
    w.popup = open && !close;
}
