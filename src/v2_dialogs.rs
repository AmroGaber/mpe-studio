use super::*;
use super::ui::{cell, details, event_picker, summary_window};

enum BrowserAction {
    Source(i32),
    Open(i32),
    TestAll(i32),
    SaveOrder,
    Move(isize),
}

fn arrow_button(ui: &mut egui::Ui, up: bool, enabled: bool) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(42.0, 42.0), Sense::click());
        let visuals = ui.style().interact(&response);
        ui.painter().rect(rect, 3.0, visuals.bg_fill, visuals.bg_stroke, egui::StrokeKind::Inside);
        let c = rect.center();
        let d = if up { -1.0 } else { 1.0 };
        let stroke = egui::Stroke::new(2.5_f32, visuals.fg_stroke.color);
        let tip = c + Vec2::new(0.0, 10.0 * d);
        ui.painter().line_segment([c - Vec2::new(0.0, 10.0 * d), tip], stroke);
        ui.painter().line_segment([tip, tip + Vec2::new(-9.0, -9.0 * d)], stroke);
        ui.painter().line_segment([tip, tip + Vec2::new(9.0, -9.0 * d)], stroke);
        response.on_hover_text(if up { "Move selected rule up" } else { "Move selected rule down" })
    }).inner
}

impl Studio {
    fn open_browser(&mut self) {
        if self.connection.is_some() {
            self.show_browser = true;
        } else {
            self.show_connect = true;
        }
    }

    fn clone_current(&mut self) {
        let cloned = self.ws[1].rule.clone_as_custom();
        self.ws[1].rule = cloned;
        self.ws[1].multi = None;
        self.ws[1].invalidate();
        self.sub_selected = None;
        self.sub_editor = None;
        self.show_details = true;
        self.status = "Created a custom copy. Save it to the database when ready.".into();
    }

    fn connect_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_connect { return; }
        let mut open = true;
        let mut connect = false;
        let mut cancel = false;
        egui::Window::new("Connect to Database")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_enabled_ui(!self.busy, |ui| {
                    egui::Grid::new("connection-fields").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label("Server");
                        ui.add(egui::TextEdit::singleline(&mut self.settings.server).desired_width(280.0).hint_text("localhost or server,1433"));
                        ui.end_row();
                        ui.label("Database");
                        ui.add(egui::TextEdit::singleline(&mut self.settings.database).desired_width(280.0));
                        ui.end_row();
                        ui.label("Username");
                        ui.add(egui::TextEdit::singleline(&mut self.settings.username).desired_width(280.0));
                        ui.end_row();
                        ui.label("Password");
                        let r = ui.add(egui::TextEdit::singleline(&mut self.password).password(true).desired_width(280.0));
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            connect = true;
                        }
                        ui.end_row();
                    });
                });
                if !self.error.is_empty() {
                    ui.set_max_width(430.0);
                    ui.colored_label(Color32::from_rgb(180, 30, 30), &self.error);
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.busy, egui::Button::new("Connect")).clicked() { connect = true; }
                    if ui.button("Cancel").clicked() { cancel = true; }
                    if self.busy { ui.spinner(); }
                });
            });
        if connect && !self.busy {
            if self.settings.server.trim().is_empty() || self.settings.database.trim().is_empty() {
                self.error = "Enter the server and database names.".into();
            } else {
                self.connect();
            }
        }
        if !open || cancel { self.show_connect = false; }
    }

    fn browser_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_browser || self.connection.is_none() { return; }
        let mut open = true;
        let mut action = None;
        let locked = self.busy || self.test.is_some();
        let order_dirty = self.order_dirty();
        let screen = ctx.screen_rect();
        egui::Window::new("Rule Browser")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([ (screen.width() - 60.0).max(900.0), (screen.height() - 100.0).max(500.0) ])
            .default_pos([30.0, 50.0])
            .show(ctx, |ui| {
                let height = (ui.available_height() - 100.0).max(300.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(270.0, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(270.0);
                        ui.label(RichText::new("Log Message Source Types").strong());
                        ui.add(egui::TextEdit::singleline(&mut self.browser_filter)
                            .hint_text("Filter log source types").desired_width(f32::INFINITY));
                        let f = self.browser_filter.to_lowercase();
                        let sources: Vec<_> = self.info.sources.iter()
                            .filter(|s| f.is_empty() || s.name.to_lowercase().contains(&f)).collect();
                        egui::ScrollArea::both().id_salt("browser-sources")
                            .max_height(height - 55.0).auto_shrink([false, false]).show_rows(ui, 20.0, sources.len(), |ui, range| {
                                for i in range {
                                    let s = sources[i];
                                    let r = ui.add_enabled(!locked && !order_dirty,
                                        egui::SelectableLabel::new(self.browser_source == Some(s.id), &s.name));
                                    if r.clicked() { action = Some(BrowserAction::Source(s.id)); }
                                }
                            });
                    });
                    ui.separator();
                    let right_width = (ui.available_width() - 58.0).max(400.0);
                    ui.allocate_ui_with_layout(Vec2::new(right_width, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(right_width);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("MPE Rules").strong());
                            ui.add(egui::TextEdit::singleline(&mut self.browser_rule_filter).hint_text("Filter by name, ID, or regex"));
                            egui::ComboBox::from_id_salt("browser-status")
                                .selected_text(self.browser_status.map(|s| s.as_str()).unwrap_or("All statuses"))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.browser_status, None, "All statuses");
                                    for s in RuleStatus::all() {
                                        ui.selectable_value(&mut self.browser_status, Some(s), s.as_str());
                                    }
                                });
                            egui::ComboBox::from_id_salt("browser-type")
                                .selected_text(["All types", "Custom", "System"][self.browser_type])
                                .show_ui(ui, |ui| {
                                    for (i, name) in ["All types", "Custom", "System"].iter().enumerate() {
                                        ui.selectable_value(&mut self.browser_type, i, *name);
                                    }
                                });
                            if let Some(src) = self.browser_source {
                                if ui.add_enabled(!locked && !order_dirty, egui::Button::new("Refresh")).clicked() {
                                    action = Some(BrowserAction::Source(src));
                                }
                            }
                        });
                        if self.browser_source.is_none() {
                            ui.label("Select a log message source type on the left.");
                        }
                        let f = self.browser_rule_filter.to_lowercase();
                        let indices: Vec<usize> = self.browser_rules.iter().enumerate().filter(|(_, r)| {
                            (f.is_empty() || r.name.to_lowercase().contains(&f) || r.regex.to_lowercase().contains(&f)
                                || r.id.to_string() == f || r.regex_id.to_string() == f)
                            && self.browser_status.map(|s| s == r.status).unwrap_or(true)
                            && (self.browser_type == 0 || (self.browser_type == 1) == r.is_custom())
                        }).map(|(i, _)| i).collect();

                        let cols = [
                            ("SortOrder", 75.0), ("MPERuleID", 105.0), ("MPERuleRegexID", 120.0),
                            ("Name", 250.0), ("Regex", 400.0), ("SortAbove", 100.0),
                            ("AutoSort", 75.0), ("RuleStatus", 100.0), ("Type", 75.0),
                        ];
                        egui::ScrollArea::horizontal().id_salt("browser-h").auto_shrink([false, false]).show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                ui.horizontal(|ui| {
                                    for (name, width) in cols { cell(ui, name, width, false, true, Color32::BLACK); }
                                });
                                egui::ScrollArea::vertical().id_salt("browser-v")
                                    .max_height(height - 65.0).auto_shrink([false, false])
                                    .show_rows(ui, 25.0, indices.len(), |ui, range| {
                                        for p in range {
                                            let i = indices[p];
                                            let r = &self.browser_rules[i];
                                            let order = if order_dirty { (i + 1).to_string() } else { r.sort_order.to_string() };
                                            let moved = order_dirty && self.browser_original.get(i).map(|o| o.id != r.id).unwrap_or(false);
                                            let values = [
                                                order, r.id.to_string(), r.regex_id.to_string(), r.name.clone(),
                                                r.regex.chars().take(300).collect(), r.sort_above.clone(),
                                                if r.auto_sort && !moved { "True".into() } else { "False".into() },
                                                r.status.as_str().into(),
                                                if r.is_custom() { "Custom".into() } else { "System".into() },
                                            ];
                                            ui.horizontal(|ui| {
                                                for (v, (_, width)) in values.iter().zip(cols.iter()) {
                                                    let response = cell(ui, v, *width, self.browser_selected == Some(r.id), false, Color32::BLACK);
                                                    if response.clicked() { self.browser_selected = Some(r.id); }
                                                    if response.double_clicked() && !locked {
                                                        action = Some(BrowserAction::Open(r.id));
                                                    }
                                                }
                                            });
                                        }
                                    });
                            });
                        });
                    });
                    ui.vertical(|ui| {
                        let selected = self.browser_selected.and_then(|id| self.browser_rules.iter().position(|r| r.id == id));
                        let can_up = selected.map(|i| i > 0).unwrap_or(false);
                        let can_down = selected.map(|i| i + 1 < self.browser_rules.len()).unwrap_or(false);
                        if arrow_button(ui, true, !locked && can_up).clicked() {
                            action = Some(BrowserAction::Move(-1));
                        }
                        if arrow_button(ui, false, !locked && can_down).clicked() {
                            action = Some(BrowserAction::Move(1));
                        }
                    });
                });

                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let selected = self.browser_selected;
                    if ui.add_enabled(!locked && selected.is_some(), egui::Button::new("Open Single Rule")).clicked() {
                        if let Some(id) = selected { action = Some(BrowserAction::Open(id)); }
                    }
                    if ui.add_enabled(
                        !locked && self.browser_source.is_some() && !self.browser_rules.is_empty(),
                        egui::Button::new(RichText::new("Test All Rules").color(Color32::WHITE))
                            .fill(Color32::from_rgb(23, 105, 170)),
                    ).clicked() {
                        if let Some(src) = self.browser_source { action = Some(BrowserAction::TestAll(src)); }
                    }
                    ui.separator();
                    if ui.add_enabled(!locked && order_dirty, egui::Button::new("Save Order")).clicked() {
                        action = Some(BrowserAction::SaveOrder);
                    }
                    if ui.add_enabled(!locked && order_dirty, egui::Button::new("Discard Order Changes")).clicked() {
                        self.browser_rules = self.browser_original.clone();
                    }
                    if self.order_dirty() {
                        ui.colored_label(Color32::from_rgb(150, 90, 0), "Unsaved order. Tests will use the displayed order.");
                    }
                    ui.label("Custom base rules are evaluated before system base rules.");
                });
                if !self.error.is_empty() {
                    ui.colored_label(Color32::from_rgb(180, 30, 30), &self.error);
                }
            });
        if !open { self.show_browser = false; }

        match action {
            Some(BrowserAction::Source(src)) => self.load_browser(src),
            Some(BrowserAction::Open(id)) => self.request(Pending::Load(id)),
            Some(BrowserAction::TestAll(src)) => {
                self.ws[1].multi = Some(src);
                self.ws[1].reset_results();
                self.show_browser = false;
                self.tab = Tab::Database;
                self.run_tests(1);
            }
            Some(BrowserAction::SaveOrder) => {
                if let Some(src) = self.browser_source {
                    let original = self.browser_original.clone();
                    let changed = self.browser_rules.clone();
                    self.db_task("Saving rule order...", move |mut c| async move {
                        Ok(Msg::Browser(src, db::save_order(&mut c, src, &original, &changed).await?))
                    });
                }
            }
            Some(BrowserAction::Move(delta)) => {
                if let Some(i) = self.browser_selected.and_then(|id| self.browser_rules.iter().position(|r| r.id == id)) {
                    let f = self.browser_rule_filter.to_lowercase();
                    let mut j = i as isize + delta;
                    while j >= 0 && (j as usize) < self.browser_rules.len() {
                        let r = &self.browser_rules[j as usize];
                        let visible = (f.is_empty() || r.name.to_lowercase().contains(&f) || r.regex.to_lowercase().contains(&f)
                            || r.id.to_string() == f || r.regex_id.to_string() == f)
                            && self.browser_status.map(|s| s == r.status).unwrap_or(true)
                            && (self.browser_type == 0 || (self.browser_type == 1) == r.is_custom());
                        if visible { break; }
                        j += delta;
                    }
                    if j >= 0 && (j as usize) < self.browser_rules.len() {
                        let r = self.browser_rules.remove(i);
                        self.browser_rules.insert(j as usize, r);
                        if self.ws[1].multi.is_some() && self.ws[1].result.is_some() {
                            self.ws[1].stale = true;
                        }
                    }
                }
            }
            None => {}
        }
    }

    fn save_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_save { return; }
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        let locked = self.busy || self.test.is_some();
        egui::Window::new("Save Rule to Database")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(650.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                if let Some(c) = &self.connection {
                    ui.label(format!("Database: {} on {}", c.database, c.server));
                }
                let r = &self.ws[1].rule;
                if let Some(id) = r.id {
                    ui.label(format!("Update existing custom rule {id}"));
                } else {
                    ui.label("Create a new custom rule");
                }
                ui.separator();
                let mut changed = false;
                egui::ScrollArea::vertical().id_salt("save-scroll").max_height((ctx.screen_rect().height() - 230.0).max(250.0)).show(ui, |ui| {
                    ui.add_enabled_ui(!locked, |ui| {
                        changed = details(ui, &mut self.ws[1].rule, &self.info, &mut self.event_filter,
                                          &mut self.source_filter, &mut self.source_selected_only, "save");
                    });
                });
                if changed { self.ws[1].invalidate(); }
                ui.separator();
                let validation = db::validate(&self.ws[1].rule).and_then(|_| {
                    testing::prepare(&self.ws[1].rule.regex, self.ws[1].rule.ignore_case, self.ws[1].rule.multiline).map(|_| ())
                });
                if let Err(e) = &validation {
                    ui.colored_label(Color32::from_rgb(150, 90, 0), e.to_string());
                }
                if self.ws[1].rule.status == RuleStatus::Production {
                    ui.label("This rule will be saved with Production status.");
                }
                if !self.error.is_empty() {
                    ui.colored_label(Color32::from_rgb(180, 30, 30), &self.error);
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(!locked && validation.is_ok(), egui::Button::new("Save to Database")).clicked() {
                        save = true;
                    }
                    if ui.add_enabled(!self.busy, egui::Button::new("Cancel")).clicked() { cancel = true; }
                    if self.busy { ui.spinner(); }
                });
            });
        if save {
            let rule = self.ws[1].rule.clone();
            let original = self.original.clone();
            self.db_task("Saving rule to database...", move |mut c| async move {
                let saved = db::save(&mut c, &rule, Some(&original)).await?;
                let msg = format!("Saved rule {} to the database (ID {}).", saved.name, saved.id.unwrap_or_default());
                Ok(Msg::Loaded(saved, msg))
            });
        }
        if (!open || cancel) && !self.busy { self.show_save = false; }
    }

    fn subrule_dialog(&mut self, ctx: &egui::Context) {
        let Some(editor) = self.sub_editor.as_mut() else { return; };
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let editable = editor.sub.is_custom() && !self.busy && self.test.is_none();
        egui::Window::new("Sub-Rule")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(620.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                if !editor.sub.is_custom() {
                    ui.label("System sub-rule - read only. Clone it to create a custom copy.");
                }
                ui.add_enabled_ui(editable, |ui| {
                    egui::Grid::new("sub-edit-fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        ui.label("Name");
                        ui.add(egui::TextEdit::singleline(&mut editor.sub.name).char_limit(50).desired_width(400.0));
                        ui.end_row();
                        ui.label("Common Event");
                        event_picker(ui, "sub-event", &mut editor.sub.common_event_id, &mut editor.event_filter, &self.info.events, editable);
                        ui.end_row();
                        ui.label("Rule Status");
                        ui.horizontal(|ui| {
                            for s in RuleStatus::all() {
                                ui.radio_value(&mut editor.sub.status, s, s.as_str());
                            }
                        });
                        ui.end_row();
                        ui.label("Sort Order");
                        ui.add(egui::DragValue::new(&mut editor.sub.sort_order));
                        ui.end_row();
                    });
                    ui.separator();
                    ui.label(RichText::new("Mapping Conditions").strong());
                    ui.label("Use * for any value, =value for an exact match, !=value to exclude a value, or <regex> for a regular expression.");
                    let mut remove = None;
                    egui::ScrollArea::vertical().id_salt("sub-maps").max_height(300.0).show(ui, |ui| {
                        egui::Grid::new("sub-map-grid").num_columns(3).spacing([10.0, 5.0]).show(ui, |ui| {
                            for (k, v) in editor.sub.maps.iter_mut() {
                                ui.monospace(k);
                                ui.add(egui::TextEdit::singleline(v).desired_width(380.0));
                                if ui.small_button("Remove").clicked() { remove = Some(k.clone()); }
                                ui.end_row();
                            }
                        });
                    });
                    if let Some(k) = remove { editor.sub.maps.remove(&k); }
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("new-sub-field")
                            .selected_text(&editor.new_field)
                            .height(300.0)
                            .show_ui(ui, |ui| {
                                for col in db::MAP_COLUMNS {
                                    let tag = db::map_tag(col);
                                    ui.selectable_value(&mut editor.new_field, tag.clone(), tag);
                                }
                            });
                        if ui.add_enabled(!editor.sub.maps.contains_key(&editor.new_field), egui::Button::new("Add Condition")).clicked() {
                            editor.sub.maps.insert(editor.new_field.clone(), "*".into());
                        }
                    });
                });
                if !editor.error.is_empty() {
                    ui.colored_label(Color32::from_rgb(180, 30, 30), &editor.error);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if editable && ui.button("Apply").clicked() { apply = true; }
                    if ui.button(if editable { "Cancel" } else { "Close" }).clicked() { cancel = true; }
                });
            });
        if apply {
            let e = editor;
            if e.sub.name.trim().is_empty() {
                e.error = "Enter a sub-rule name.".into();
            } else if e.sub.common_event_id.is_none() {
                e.error = "Select a Common Event.".into();
            } else {
                let sub = e.sub.clone();
                let w = &mut self.ws[1];
                if let Some(i) = e.index.filter(|i| *i < w.rule.subrules.len()) {
                    w.rule.subrules[i] = sub.clone();
                } else {
                    w.rule.subrules.push(sub.clone());
                }
                w.rule.subrules.sort_by_key(|s| s.sort_order);
                self.sub_selected = w.rule.subrules.iter().position(|s| *s == sub);
                w.invalidate();
                self.sub_editor = None;
                self.status = "Sub-rule applied. Save the rule to write changes to the database.".into();
                return;
            }
        }
        if !open || cancel { self.sub_editor = None; }
    }

    fn manual_dialog(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.manual else { return; };
        let mut open = true;
        let mut add = false;
        let mut cancel = false;
        egui::Window::new("Import Logs Manually")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(800.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.checkbox(&mut self.manual_multiline, "Treat all text as one multiline log");
                if !self.manual_multiline { ui.label("Each non-empty line is imported as a separate log."); }
                egui::ScrollArea::vertical().max_height(450.0).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut self.manual_text)
                        .code_editor().desired_rows(16).desired_width(f32::INFINITY)
                        .hint_text("Paste or type log messages here"));
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.manual_text.is_empty() && !self.busy && self.test.is_none(),
                                      egui::Button::new("Import")).clicked() {
                        add = true;
                    }
                    if ui.button("Cancel").clicked() { cancel = true; }
                });
            });
        if add {
            let logs: Vec<ImportedLog> = if self.manual_multiline {
                vec![ImportedLog { message: self.manual_text.clone(), ..Default::default() }]
            } else {
                self.manual_text.lines().filter(|l| !l.is_empty())
                    .map(|l| ImportedLog { message: l.to_string(), ..Default::default() }).collect()
            };
            let count = logs.len();
            self.add_logs(tab, logs);
            self.status = format!("Imported {count} logs.");
            self.manual = None;
            self.manual_text.clear();
        } else if !open || cancel {
            self.manual = None;
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending.clone() else { return; };
        let mut discard = false;
        let mut cancel = false;
        egui::Modal::new(egui::Id::new("unsaved-confirm")).show(ctx, |ui| {
            ui.heading("Unsaved Changes");
            ui.label("The current database rule has unsaved changes. Discard them and continue?");
            ui.horizontal(|ui| {
                if ui.button("Discard Changes").clicked() { discard = true; }
                if ui.button("Cancel").clicked() { cancel = true; }
            });
        });
        if discard {
            self.pending = None;
            self.execute(action);
        } else if cancel {
            self.pending = None;
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let locked = self.busy || self.test.is_some();
        match self.tab {
            Tab::Offline => {
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!locked, |ui| {
                        if ui.button("New").clicked() {
                            let w = &mut self.ws[0];
                            w.rule = DbRule { name: "Offline Regex".into(), ..Default::default() };
                            w.invalidate();
                            w.highlight = None;
                        }
                        if ui.button("Send to Database Rule Builder").clicked() {
                            if self.connection.is_none() {
                                self.tab = Tab::Database;
                                self.show_connect = true;
                                self.status = "Connect to the database, then use Use Regex from Tab 1.".into();
                            } else {
                                self.tab = Tab::Database;
                                self.use_offline_regex();
                            }
                        }
                    });
                });
            }
            Tab::Database => {
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(!locked, |ui| {
                        if self.connection.is_none() {
                            if ui.button("Connect to Database").clicked() { self.show_connect = true; }
                        } else if ui.button("Disconnect").clicked() {
                            self.request(Pending::Disconnect);
                        }
                        if ui.button("Open Rule Browser").clicked() { self.open_browser(); }
                        if ui.add_enabled(self.connection.is_some(), egui::Button::new("New Rule")).clicked() {
                            self.request(Pending::New);
                        }
                        let can_save = self.connection.is_some() && self.ws[1].rule.is_custom();
                        if ui.add_enabled(can_save, egui::Button::new(RichText::new("Save to Database").color(Color32::WHITE))
                            .fill(Color32::from_rgb(23, 105, 170))).clicked() {
                            self.error.clear();
                            self.show_save = true;
                        }
                        if ui.add_enabled(self.connection.is_some(), egui::Button::new("Clone as Custom")).clicked() {
                            self.clone_current();
                        }
                        if ui.add_enabled(self.connection.is_some(), egui::Button::new("Use Regex from Tab 1")).clicked() {
                            self.use_offline_regex();
                        }
                    });
                    if self.connection.is_some() {
                        let r = &self.ws[1].rule;
                        let name = if r.name.is_empty() { "New Rule" } else { &r.name };
                        ui.label(format!("Rule: {name}{}", if self.dirty() { " *" } else { "" }));
                    }
                });
            }
            Tab::Community => {}
        }
    }

    fn use_offline_regex(&mut self) {
        if !self.ws[1].rule.is_custom() {
            self.error = "Clone the system rule or create a new rule before copying a regex into it.".into();
            return;
        }
        let regex = self.ws[0].rule.regex.clone();
        let ignore = self.ws[0].rule.ignore_case;
        let multiline = self.ws[0].rule.multiline;
        let w = &mut self.ws[1];
        w.rule.regex = regex;
        w.rule.ignore_case = ignore;
        w.rule.multiline = multiline;
        w.multi = None;
        w.invalidate();
        self.status = "Copied the offline regular expression to Database Rule Builder.".into();
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        if self.busy || self.test.is_some() || self.ws.iter().any(|w| w.changed.is_some() || w.preview_rx.is_some()) {
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            let confirmed = ctx.data(|d| d.get_temp::<bool>(egui::Id::new("close-confirmed"))).unwrap_or(false);
            if !confirmed && (self.dirty() || self.order_dirty()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("close-prompt"), true));
            }
        }

        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (Tab::Offline, "1  Offline Regex Tester"),
                    (Tab::Database, "2  Database Rule Builder"),
                    (Tab::Community, "3  Community Parsers"),
                ] {
                    let selected = self.tab == tab;
                    let text = RichText::new(label).size(15.0);
                    let text = if selected { text.strong().color(Color32::from_rgb(12, 83, 145)) } else { text };
                    if ui.add(egui::Button::new(text).fill(if selected {
                        Color32::from_rgb(210, 231, 248)
                    } else {
                        Color32::from_rgb(235, 235, 235)
                    }).min_size(Vec2::new(190.0, 30.0))).clicked() {
                        self.tab = tab;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(c) = &self.connection {
                        ui.colored_label(Color32::from_rgb(18, 107, 50), format!("Connected to {} on {}", c.database, c.server));
                    } else {
                        ui.label("Offline");
                    }
                });
            });
            ui.add_space(3.0);
            self.toolbar(ui);
            ui.add_space(3.0);
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if self.busy { ui.spinner(); }
                ui.label(&self.status);
                if let Some(t) = &self.test {
                    let p = t.progress.load(Ordering::Relaxed);
                    ui.add(egui::ProgressBar::new(if t.total == 0 { 0.0 } else { p as f32 / t.total as f32 })
                        .desired_width(180.0).text(format!("{p} / {}", t.total)));
                    if ui.button("Cancel").clicked() { t.cancel.store(true, Ordering::Relaxed); }
                }
            });
            if !self.error.is_empty() {
                ui.horizontal(|ui| {
                    ui.colored_label(Color32::from_rgb(180, 30, 30), &self.error);
                    if ui.small_button("Dismiss").clicked() { self.error.clear(); }
                });
            }
        });

        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() && self.tab != Tab::Community && !self.busy && self.test.is_none() {
            let tab = self.tab.idx();
            for file in dropped {
                if let Some(path) = file.path {
                    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                    if ext == "llx" {
                        match llx::load(&path) {
                            Ok(mut logs) => {
                                for l in &mut logs {
                                    if let Some(name) = l.source_type_id.and_then(|id| self.info.sources.iter().find(|s| s.id == id)).map(|s| s.name.clone()) {
                                        l.source_type = name;
                                    }
                                }
                                let count = logs.len();
                                self.add_logs(tab, logs);
                                self.status = format!("Imported {count} logs from LLX.");
                            }
                            Err(e) => self.error = format!("{e:#}"),
                        }
                    } else if ext == "txt" || ext == "log" {
                        match std::fs::read(&path) {
                            Ok(bytes) => {
                                let text = decode_text(&bytes);
                                let logs: Vec<_> = text.lines().filter(|l| !l.is_empty())
                                    .map(|l| ImportedLog { message: l.into(), ..Default::default() }).collect();
                                let count = logs.len();
                                self.add_logs(tab, logs);
                                self.status = format!("Imported {count} logs.");
                            }
                            Err(e) => self.error = format!("Could not read the log file: {e}"),
                        }
                    } else {
                        self.error = "Drop an .llx, .log, or .txt file to import logs.".into();
                    }
                }
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            match self.tab {
                Tab::Offline | Tab::Database => {
                    let tab = self.tab.idx();
                    egui::ScrollArea::vertical().id_salt(("workspace", tab)).auto_shrink([false, false]).show(ui, |ui| {
                        self.workspace_ui(ui, tab);
                    });
                }
                Tab::Community => {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| {
                        ui.heading("Community Parsers");
                        ui.add_space(8.0);
                        ui.label("Experimental - this tab is not available for testing yet.");
                        ui.label("Viewing, uploading, and downloading shared custom parsers will be added after further design.");
                    });
                }
            }
        });

        self.connect_dialog(ctx);
        self.browser_dialog(ctx);
        self.save_dialog(ctx);
        self.subrule_dialog(ctx);
        self.manual_dialog(ctx);

        if self.tab != Tab::Community {
            let tab = self.tab.idx();
            if self.ws[tab].popup {
                let title = if let Some(src) = self.ws[tab].multi {
                    format!("All rules - {}", self.source_name(src))
                } else if tab == 0 {
                    "Offline Regex Tester".into()
                } else {
                    self.ws[tab].rule.name.clone()
                };
                summary_window(ctx, &mut self.ws[tab], &title);
            }
        }
        self.confirm_dialog(ctx);

        if ctx.data(|d| d.get_temp::<bool>(egui::Id::new("close-prompt"))).unwrap_or(false) {
            egui::Modal::new(egui::Id::new("close-confirm")).show(ctx, |ui| {
                ui.heading("Unsaved Changes");
                ui.label("There are unsaved database changes. Close MPE Studio and discard them?");
                ui.horizontal(|ui| {
                    if ui.button("Discard and Close").clicked() {
                        ctx.data_mut(|d| {
                            d.insert_temp(egui::Id::new("close-confirmed"), true);
                            d.insert_temp(egui::Id::new("close-prompt"), false);
                        });
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button("Cancel").clicked() {
                        ctx.data_mut(|d| d.insert_temp(egui::Id::new("close-prompt"), false));
                    }
                });
            });
        }
    }
}
