//! Терминал CLI: вывод, ввод строки, история, TAB-автодополнение, «?».

use super::theme;
use super::App;
use crate::cli::{self, LineKind, TabResult};
use crate::model::DevId;
use egui::{FontId, RichText, TextStyle, Ui};

pub fn cli_view(app: &mut App, ui: &mut Ui) {
    let Some(dev) = app.cli_dev else {
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("Консоль не открыта")
                    .size(15.0)
                    .color(theme::muted()),
            );
            ui.label(
                RichText::new(
                    "Двойной клик по устройству, кнопка «Консоль» в инспекторе\nили меню «Инструменты → Открыть CLI».",
                )
                .small()
                .color(theme::muted()),
            );
            if let Some(id) = app.selected {
                if ui.button("Открыть консоль выделенного").clicked() {
                    app.open_cli(id);
                }
            }
        });
        return;
    };
    cli_view_for(app, ui, dev);
}

/// Консоль конкретного устройства (используется и в доке, и в отдельном окне).
pub fn cli_view_for(app: &mut App, ui: &mut Ui, dev: DevId) {
    if !app.sessions.contains_key(&dev) {
        let s = cli::CliSession::new(&app.topo, dev);
        app.sessions.insert(dev, s);
    }
    let prompt = app
        .sessions
        .get(&dev)
        .map(|s| s.prompt(&app.topo))
        .unwrap_or_default();

    let input_h = 34.0;
    let font_size = app.cli_font.clamp(9.0, 20.0);
    let avail = ui.available_size();
    // Не позволяем содержимому «раздувать» окно на весь экран при ресайзе.
    let out_h = if avail.y.is_finite() {
        (avail.y - input_h).clamp(90.0, 820.0)
    } else {
        320.0
    };
    let input_w = if avail.x.is_finite() {
        (avail.x - 150.0).clamp(120.0, 1300.0)
    } else {
        480.0
    };

    egui::ScrollArea::vertical()
        .id_salt(("cli_out", dev))
        .max_height(out_h)
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let Some(session) = app.sessions.get(&dev) else {
                return;
            };
            let start = session.output.len().saturating_sub(700);
            for line in &session.output[start..] {
                let color = theme::term_color(line.kind);
                let mut rt = RichText::new(&line.text)
                    .monospace()
                    .size(font_size)
                    .color(color);
                if matches!(line.kind, LineKind::Command) {
                    rt = rt.strong();
                }
                ui.label(rt);
            }
        });

    ui.separator();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(&prompt)
                .monospace()
                .size(font_size + 0.5)
                .color(theme::accent())
                .strong(),
        );
        let session = app.sessions.get_mut(&dev).unwrap();
        let id = egui::Id::new(("cli_input", dev));

        // Если фокус нигде не стоит (после клика по кнопке/канвасу) —
        // возвращаем его в строку ввода, чтобы команды принимались сразу.
        if ui.memory(|m| m.focused()).is_none() {
            ui.memory_mut(|m| m.request_focus(id));
        }

        // Клавиши перехватываем ДО TextEdit: иначе поле ввода поглощает
        // Enter/Tab и команда срабатывала только со второго нажатия.
        let had_focus = ui.memory(|m| m.has_focus(id));
        let enter = had_focus
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let tab = had_focus
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
        let up = had_focus
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
        let down = had_focus
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));

        let resp = ui.add(
            egui::TextEdit::singleline(&mut session.input)
                .id(id)
                .font(egui::FontId::monospace(font_size))
                .desired_width(input_w)
                .lock_focus(true)
                .hint_text("введите команду, TAB — автодополнение, ? — справка"),
        );
        if app.focus_cli {
            resp.request_focus();
            app.focus_cli = false;
        }

        if tab {
            session.input = session.input.replace('\t', "");
            let current = session.input.clone();
            match cli::tab_complete(session, &app.topo, &current) {
                TabResult::Insert(s) => {
                    session.input = s;
                    let n = session.input.chars().count();
                    let mut st =
                        egui::widgets::text_edit::TextEditState::load(ui.ctx(), id)
                            .unwrap_or_default();
                    st.cursor.set_char_range(Some(
                        egui::text_selection::CCursorRange::one(egui::text::CCursor::new(n)),
                    ));
                    st.store(ui.ctx(), id);
                }
                TabResult::List(items) => {
                    session.push(
                        LineKind::Info,
                        format!("Возможные варианты: {}", items.join("  ")),
                    );
                }
                TabResult::None => {}
            }
            ui.memory_mut(|m| m.request_focus(id));
        }

        if up {
            session.history_prev();
        }
        if down {
            session.history_next();
        }

        if enter {
            let line = session.input.trim().to_string();
            if line == "?" {
                session.show_help(&app.topo);
                session.input.clear();
            } else if line.ends_with('?') {
                let helps = cli::question_help(session, &app.topo, &line);
                session.push(LineKind::Command, format!("{prompt} {}", session.input));
                if helps.is_empty() {
                    session.push(LineKind::Error, "% Нет подсказок для этой команды");
                } else {
                    for h in helps {
                        session.push(LineKind::Normal, format!("  {h}"));
                    }
                }
                session.input.clear();
            } else if line.is_empty() {
                session.push(LineKind::Command, prompt.clone());
            } else if app.simulation && line.to_ascii_lowercase().starts_with("ping") {
                // В режиме симуляции ping из Command Prompt идёт серией round-trip
                // пакетов (туда-обратно), по одному через очередь симуляции.
                let tokens: Vec<&str> = line.split_whitespace().collect();
                let ip = tokens.iter().find_map(|w| w.parse::<std::net::Ipv4Addr>().ok());
                session.push(LineKind::Command, format!("{prompt} {}", session.input));
                match ip {
                    Some(ip) => {
                        let dev = session.dev;
                        let count = tokens
                            .iter()
                            .position(|w| w.eq_ignore_ascii_case("repeat"))
                            .and_then(|i| tokens.get(i + 1))
                            .and_then(|s| s.parse::<u32>().ok())
                            .unwrap_or_else(|| {
                                if app
                                    .topo
                                    .device(dev)
                                    .map(|d| d.kind.category() == crate::model::Category::EndDevices)
                                    .unwrap_or(false)
                                {
                                    4
                                } else {
                                    5
                                }
                            })
                            .clamp(1, 20);
                        session.push(
                            LineKind::Normal,
                            format!("Отправка {count} ICMP-пакетов (туда-обратно) на {ip}..."),
                        );
                        session.queued_sim_ping = Some((ip, count));
                    }
                    None => session.push(LineKind::Error, "% Синтаксис: ping <ip-адрес>"),
                }
                session.input.clear();
                app.dirty = true;
            } else {
                session.execute(&mut app.topo, &line);
                app.dirty = true;
            }
            // Оставляем фокус в строке ввода для следующей команды.
            ui.memory_mut(|m| m.request_focus(id));
        }
    });

    // Подсказка снизу
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(
                "TAB — дополнить · ↑/↓ — история · ? — справка · enable → configure terminal",
            )
            .small()
            .color(theme::muted()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Очистить").clicked() {
                if let Some(s) = app.sessions.get_mut(&dev) {
                    s.output.clear();
                }
            }
            if ui.small_button("Закрыть").clicked() {
                app.cli_dev = None;
            }
        });
    });
}

#[allow(dead_code)]
fn _f(_: FontId, _: DevId) {}


/// Отдельное плавающее окно CLI (открывается из GUI устройства).
pub fn cli_window(app: &mut App, ctx: &egui::Context) {
    let Some(dev) = app.cli_window else {
        return;
    };
    let name = app
        .topo
        .device(dev)
        .map(|d| d.name.clone())
        .unwrap_or_else(|| "device".to_string());
    let model = app
        .topo
        .device(dev)
        .map(|d| d.model().to_string())
        .unwrap_or_default();
    let win_w = app.cli_w.clamp(420.0, 1400.0);
    let win_h = app.cli_h.clamp(300.0, 860.0);
    let mut open = true;
    let mut close = false;
    let resp = egui::Window::new(format!("CLI — {name} ({model})"))
        .id(egui::Id::new(("cli_window", dev, app.cli_rev)))
        .default_size(egui::vec2(win_w, win_h))
        .min_size(egui::vec2(420.0, 300.0))
        .max_size(egui::vec2(1400.0, 900.0))
        .resizable(true)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("TAB — автодополнение · ? — справка")
                        .small()
                        .color(theme::muted()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Закрыть").clicked() {
                        close = true;
                    }
                    if app.settings.show_bottom && ui.button("В док").clicked() {
                        app.open_cli(dev);
                        close = true;
                    }
                    if ui.button("Параметры").clicked() {
                        app.cli_settings_open = !app.cli_settings_open;
                    }
                    ui.separator();
                    for (idx, label) in [(0u8, "S"), (1, "M"), (2, "L")] {
                        if ui
                            .selectable_label(app.cli_size == idx, label)
                            .on_hover_text(match idx {
                                0 => "компактное окно",
                                2 => "широкое окно",
                                _ => "обычное окно",
                            })
                            .clicked()
                        {
                            app.cli_size = idx;
                            let (w, h, f) = match idx {
                                0 => (620.0, 420.0, 11.0),
                                2 => (1180.0, 760.0, 14.0),
                                _ => (860.0, 560.0, 12.5),
                            };
                            app.cli_w = w;
                            app.cli_h = h;
                            app.cli_font = f;
                            app.cli_w_edit = w;
                            app.cli_h_edit = h;
                            app.cli_font_edit = f;
                            app.cli_rev = app.cli_rev.wrapping_add(1);
                        }
                    }
                    ui.label(RichText::new("Размер:").small().color(theme::muted()));
                });
            });
            if app.cli_settings_open {
                ui.horizontal(|ui| {
                    ui.label("Ширина:");
                    ui.add(
                        egui::DragValue::new(&mut app.cli_w_edit)
                            .range(420.0..=1400.0)
                            .speed(10.0)
                            .suffix(" px"),
                    );
                    ui.label("Высота:");
                    ui.add(
                        egui::DragValue::new(&mut app.cli_h_edit)
                            .range(300.0..=860.0)
                            .speed(10.0)
                            .suffix(" px"),
                    );
                    ui.label("Шрифт:");
                    ui.add(
                        egui::DragValue::new(&mut app.cli_font_edit)
                            .range(9.0..=20.0)
                            .speed(0.5)
                            .suffix(" pt"),
                    );
                    if ui.button("Применить").clicked() {
                        app.cli_w = app.cli_w_edit;
                        app.cli_h = app.cli_h_edit;
                        app.cli_font = app.cli_font_edit;
                        app.cli_rev = app.cli_rev.wrapping_add(1);
                    }
                    if ui.button("Сбросить").clicked() {
                        app.cli_w = 860.0;
                        app.cli_h = 560.0;
                        app.cli_font = 12.5;
                        app.cli_w_edit = 860.0;
                        app.cli_h_edit = 560.0;
                        app.cli_font_edit = 12.5;
                        app.cli_size = 1;
                        app.cli_rev = app.cli_rev.wrapping_add(1);
                    }
                    ui.label(
                        RichText::new("размер и шрифт применяются к окну")
                            .small()
                            .color(theme::muted()),
                    );
                });
            }
            ui.separator();
            cli_view_for(app, ui, dev);
        });
    if close || !open {
        app.cli_window = None;
    } else if let Some(r) = resp {
        let sz = r.response.rect.size();
        if sz.x > 1.0 && sz.y > 1.0 {
            app.cli_w = sz.x;
            app.cli_h = sz.y;
            if !app.cli_settings_open {
                app.cli_w_edit = sz.x;
                app.cli_h_edit = sz.y;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw_input() -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 600.0),
            )),
            ..Default::default()
        }
    }

    /// Enter должен срабатывать с первого нажатия, хотя TextEdit тоже
    /// обрабатывает клавиатуру.
    #[test]
    fn enter_works_on_first_press() {
        let ctx = egui::Context::default();
        let id = egui::Id::new("cli_input_test");
        let mut text = String::new();

        ctx.run(raw_input(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut text).id(id));
                r.request_focus();
            });
        });

        let mut detected = false;
        let mut input = raw_input();
        input.events.push(egui::Event::Text("enable".to_string()));
        input.events.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let had_focus = ui.memory(|m| m.has_focus(id));
                detected = had_focus
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                ui.add(egui::TextEdit::singleline(&mut text).id(id));
            });
        });

        assert!(text.contains("enable"), "текст в поле: {text:?}");
        assert!(detected, "Enter должен распознаваться на первом нажатии");
    }
}