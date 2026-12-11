//! IPTV-портал: головная станция Sumavision и клиентская вкладка на ПК.

use crate::engine;
use crate::model::*;
use egui::{Align, Color32, FontId, Layout, RichText, Vec2};

use super::{theme, App};

const RUTUBE: [(&str, &str, &str); 6] = [
    ("Обзор NTS", "Знакомство с симулятором", "12:40"),
    ("Сборка топологии", "Канвас, порты, кабели", "08:15"),
    ("VLAN за 10 минут", "Access, trunk, native", "10:05"),
    ("OSPF в NTS", "Соседство и маршруты", "14:20"),
    ("IPTV и multicast", "Sumavision, каналы, EPG", "09:30"),
    ("IoT-шлюз", "Датчики и сценарии", "11:10"),
];

fn start_demo(st: &mut super::device::DeviceUi) {
    let src = super::video::demo_video();
    st.iptv_source = src.clone();
    st.video = Some(super::video::MediaPlayer::start(&src));
}

pub fn tab(app: &mut App, st: &mut super::device::DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(dev) = app.topo.device(id).cloned() else {
        return;
    };
    if dev.kind == DevKind::Sumavision {
        admin(app, st, ui, id);
    } else {
        client(app, st, ui, &dev);
    }
}

fn admin(app: &mut App, _st: &mut super::device::DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(dev) = app.topo.device(id).cloned() else {
        return;
    };
    let mut cfg = dev.iptv.clone();

    ui.horizontal(|ui| {
        ui.label(RichText::new("SUMAVISION").size(20.0).strong().color(theme::accent()));
        ui.label(RichText::new("IPTV Headend").size(16.0).color(theme::muted()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if cfg.enabled {
                ui.label(RichText::new("● В ЭФИРЕ").color(theme::ok()).strong());
            } else {
                ui.label(RichText::new("● ВЫКЛЮЧЕН").color(theme::err()).strong());
            }
        });
    });
    ui.label(
        RichText::new("Головная станция: формирование multicast-потока, пакет каналов, EPG, CAS и портал RUTUBE.")
            .small()
            .color(theme::muted()),
    );
    ui.separator();

    ui.horizontal(|ui| {
        ui.checkbox(&mut cfg.enabled, "Сервис IPTV включён");
        ui.checkbox(&mut cfg.cas, "CAS / DRM");
        ui.checkbox(&mut cfg.epg, "EPG");
        ui.checkbox(&mut cfg.rutube, "RUTUBE");
    });
    ui.horizontal(|ui| {
        ui.label("Пакет:");
        ui.add(egui::TextEdit::singleline(&mut cfg.package).desired_width(220.0));
        ui.label("Multicast:");
        ui.label(RichText::new("239.0.0.0/24 : 1234").monospace().color(theme::muted()));
    });
    ui.separator();

    ui.horizontal(|ui| {
        ui.label(RichText::new("Каналы").strong().size(15.0));
        if ui.small_button("Включить все").clicked() {
            for c in &mut cfg.channels {
                c.enabled = true;
            }
        }
        if ui.small_button("Выключить все").clicked() {
            for c in &mut cfg.channels {
                c.enabled = false;
            }
        }
        let on = cfg.channels.iter().filter(|c| c.enabled).count();
        ui.label(
            RichText::new(format!("{on} из {} в пакете", cfg.channels.len()))
                .small()
                .color(theme::muted()),
        );
    });

    egui::ScrollArea::vertical()
        .id_salt(("iptv_channels_admin", id))
        .max_height(330.0)
        .show(ui, |ui| {
            egui::Grid::new(("iptv_grid", id))
                .num_columns(5)
                .striped(true)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("№").small().color(theme::muted()));
                    ui.label(RichText::new("Канал").small().color(theme::muted()));
                    ui.label(RichText::new("Группа").small().color(theme::muted()));
                    ui.label(RichText::new("Multicast").small().color(theme::muted()));
                    ui.label(RichText::new("Эфир").small().color(theme::muted()));
                    ui.end_row();
                    for ch in &mut cfg.channels {
                        ui.label(RichText::new(format!("{:02}", ch.number)).monospace());
                        ui.label(&ch.name);
                        ui.label(RichText::new(&ch.group).small().color(theme::muted()));
                        ui.label(RichText::new(&ch.multicast).monospace().small());
                        ui.checkbox(&mut ch.enabled, "");
                        ui.end_row();
                    }
                });
        });

    ui.separator();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Клиент: откройте компьютер → вкладка IPTV. Поток доступен при наличии маршрута до головной станции.")
                .small()
                .color(theme::muted()),
        );
    });

    if let Some(d) = app.topo.device_mut(id) {
        d.iptv = cfg;
    }
}

fn client(app: &mut App, st: &mut super::device::DeviceUi, ui: &mut egui::Ui, pc: &Device) {
    let pc_ip = engine::server_ip(pc);
    let head = app
        .topo
        .devices
        .values()
        .find(|d| d.kind == DevKind::Sumavision)
        .cloned();

    let Some(head) = head else {
        no_signal(
            ui,
            "В топологии нет головной станции",
            "Добавьте Sumavision IPTV и соедините его с сетью ПК.",
        );
        return;
    };
    let head_ip = engine::server_ip(&head);
    if !head.iptv.enabled {
        no_signal(
            ui,
            "Сервис IPTV выключен",
            "На Sumavision откройте вкладку IPTV и включите сервис.",
        );
        return;
    }
    let Some(pc_ip) = pc_ip else {
        no_signal(
            ui,
            "На компьютере не назначен IP",
            "Откройте Config → IP и задайте адрес, маску и шлюз.",
        );
        return;
    };
    let Some(head_ip) = head_ip else {
        no_signal(
            ui,
            "У головной станции нет IP",
            "Назначьте IP интерфейсу Sumavision.",
        );
        return;
    };
    let ping = engine::simulate_ping(&app.topo, pc.id, head_ip, None);
    if !ping.success {
        no_signal(
            ui,
            "Нет маршрута до головной станции",
            &format!(
                "ПК {pc_ip} → Sumavision {head_ip}: {}. Проверьте VLAN, шлюз и маршрутизацию.",
                ping.message
            ),
        );
        return;
    }

    let cfg = head.iptv.clone();
    let channels: Vec<IptvChannel> = cfg.channels.iter().filter(|c| c.enabled).cloned().collect();
    if channels.is_empty() {
        no_signal(
            ui,
            "В пакете нет включённых каналов",
            "Включите каналы на головной станции Sumavision.",
        );
        return;
    }
    if st.iptv_channel >= channels.len() {
        st.iptv_channel = 0;
    }
    if st.iptv_rutube >= RUTUBE.len() {
        st.iptv_rutube = 0;
    }
    if st.video.is_none() {
        start_demo(st);
    }

    // Демонстрационный таймер эфира.
    let dt = ui.ctx().input(|i| i.stable_dt) as f32;
    if st.iptv_playing && st.iptv_section != 2 {
        st.iptv_progress = (st.iptv_progress + dt * 3.0) % 100.0;
        st.iptv_anim += dt;
    }

    ui.horizontal(|ui| {
        ui.label(RichText::new("SUMAVISION").size(18.0).strong().color(theme::accent()));
        ui.label(RichText::new("IPTV").size(18.0).strong());
        ui.label(
            RichText::new(format!("{} · {}", head.name, head_ip))
                .small()
                .color(theme::muted()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("пакет: {}", cfg.package))
                    .small()
                    .color(theme::muted()),
            );
            ui.label(RichText::new("● СИГНАЛ").color(theme::ok()).strong());
        });
    });
    ui.horizontal(|ui| {
        for (i, name) in ["Телеканалы", "RUTUBE", "EPG", "О сервисе"].iter().enumerate() {
            if ui
                .selectable_label(st.iptv_section == i as u8, *name)
                .clicked()
            {
                st.iptv_section = i as u8;
                if i == 1 {
                    st.iptv_progress = 0.0;
                }
            }
        }
    });
    ui.separator();

    match st.iptv_section {
        0 => tv_portal(ui, st, &channels),
        1 => rutube_portal(ui, st),
        2 => epg(ui, &channels, st),
        _ => about(ui, &cfg, &head),
    }
}

fn no_signal(ui: &mut egui::Ui, title: &str, detail: &str) {
    ui.add_space(12.0);
    egui::Frame::new()
        .fill(theme::panel2())
        .corner_radius(8.0)
        .inner_margin(14.0)
        .show(ui, |ui| {
            ui.label(RichText::new(title).size(18.0).strong().color(theme::err()));
            ui.add_space(4.0);
            ui.label(RichText::new(detail).color(theme::muted()));
            ui.add_space(8.0);
            ui.label(
                RichText::new("Проверка: Sumavision → IPTV включён → IP и шлюз → ping до головной станции.")
                    .small()
                    .color(theme::muted()),
            );
        });
}

fn tv_portal(ui: &mut egui::Ui, st: &mut super::device::DeviceUi, channels: &[IptvChannel]) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Каналы").strong().small());
        ui.label(
            RichText::new("выберите канал — видео запустится сразу")
                .small()
                .color(theme::muted()),
        );
    });
    egui::ScrollArea::both()
        .id_salt("iptv_ch_list")
        .max_height(104.0)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, ch) in channels.iter().enumerate() {
                    let text = format!("{:02}  {}", ch.number, ch.name);
                    if ui
                        .selectable_label(st.iptv_channel == i, RichText::new(text).size(13.0))
                        .clicked()
                    {
                        st.iptv_channel = i;
                        st.iptv_playing = true;
                        st.iptv_progress = 0.0;
                        st.iptv_anim = 0.0;
                        st.iptv_shift = 0;
                        start_demo(st);
                    }
                }
            });
        });
    ui.separator();

    let ch = &channels[st.iptv_channel.min(channels.len() - 1)];
    let program = program_now(ch.number, st.iptv_progress);
    let live = st.iptv_shift == 0;
    let badge = if live { "LIVE" } else { "АРХИВ" };
    player(
        ui,
        st,
        &ch.name,
        &format!("{} · {}", ch.group, program),
        live,
        st.iptv_progress,
        badge,
        &format!("multicast {}", ch.multicast),
        st.iptv_shift,
        st.iptv_playing,
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui
            .button(if st.iptv_playing { "Пауза" } else { "Смотреть" })
            .clicked()
        {
            st.iptv_playing = !st.iptv_playing;
            if let Some(v) = &st.video {
                v.set_paused(!st.iptv_playing);
            }
        }
        if ui.button("Пред.").clicked() {
            st.iptv_channel = (st.iptv_channel + channels.len() - 1) % channels.len();
            st.iptv_progress = 0.0;
            st.iptv_anim = 0.0;
            st.iptv_shift = 0;
            start_demo(st);
        }
        if ui.button("След.").clicked() {
            st.iptv_channel = (st.iptv_channel + 1) % channels.len();
            st.iptv_progress = 0.0;
            st.iptv_anim = 0.0;
            st.iptv_shift = 0;
            start_demo(st);
        }
        ui.label("Громкость");
        ui.add(egui::Slider::new(&mut st.iptv_volume, 0.0..=1.0).show_value(false));
        ui.label(
            RichText::new(format!("канал {} из {}", st.iptv_channel + 1, channels.len()))
                .small()
                .color(theme::muted()),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Эфир:");
        for (shift, label) in [(0u32, "В эфир"), (300, "−5 мин"), (900, "−15 мин")] {
            if ui.selectable_label(st.iptv_shift == shift, label).clicked() {
                st.iptv_shift = shift;
                st.iptv_progress = 0.0;
                st.iptv_anim = 0.0;
            }
        }
        ui.label(
            RichText::new("демо-поток; архив — метка времени")
                .small()
                .color(theme::muted()),
        );
    });
}

fn rutube_portal(ui: &mut egui::Ui, st: &mut super::device::DeviceUi) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("RUTUBE").strong().size(16.0).color(theme::accent()));
        ui.label(RichText::new("Демо-библиотека").small().color(theme::muted()));
    });
    egui::ScrollArea::both()
        .id_salt("iptv_rutube_list")
        .max_height(72.0)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, (title, sub, _)) in RUTUBE.iter().enumerate() {
                    if ui
                        .selectable_label(st.iptv_rutube == i, RichText::new(*title).size(13.0))
                        .on_hover_text(*sub)
                        .clicked()
                    {
                        st.iptv_rutube = i;
                        st.iptv_playing = true;
                        st.iptv_progress = 0.0;
                        st.iptv_anim = 0.0;
                        start_demo(st);
                    }
                }
            });
        });
    ui.separator();
    let (title, sub, dur) = RUTUBE[st.iptv_rutube.min(RUTUBE.len() - 1)];
    player(
        ui,
        st,
        title,
        &format!("RUTUBE · {sub}"),
        false,
        st.iptv_progress,
        "VOD",
        &format!("продолжительность {dur}"),
        0,
        st.iptv_playing,
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui
            .button(if st.iptv_playing { "Пауза" } else { "Смотреть" })
            .clicked()
        {
            st.iptv_playing = !st.iptv_playing;
            if let Some(v) = &st.video {
                v.set_paused(!st.iptv_playing);
            }
        }
        ui.label("Громкость");
        ui.add(egui::Slider::new(&mut st.iptv_volume, 0.0..=1.0).show_value(false));
        if ui.button("Повтор").clicked() {
            st.iptv_progress = 0.0;
            st.iptv_anim = 0.0;
            st.iptv_playing = true;
            start_demo(st);
        }
    });
}

fn epg(ui: &mut egui::Ui, channels: &[IptvChannel], st: &mut super::device::DeviceUi) {
    ui.label(
        RichText::new("Программа передач на текущий час")
            .strong()
            .size(15.0),
    );
    egui::ScrollArea::vertical()
        .id_salt("iptv_epg")
        .max_height(360.0)
        .show(ui, |ui| {
            egui::Grid::new("iptv_epg_grid")
                .num_columns(3)
                .striped(true)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Канал").small().color(theme::muted()));
                    ui.label(RichText::new("Сейчас").small().color(theme::muted()));
                    ui.label(RichText::new("Далее").small().color(theme::muted()));
                    ui.end_row();
                    for ch in channels {
                        ui.label(RichText::new(format!("{:02} {}", ch.number, ch.name)).size(13.0));
                        ui.label(program_now(ch.number, st.iptv_progress));
                        ui.label(program_next(ch.number));
                        ui.end_row();
                    }
                });
        });
}

fn about(ui: &mut egui::Ui, cfg: &IptvCfg, head: &Device) {
    ui.label(RichText::new("Sumavision IPTV Headend").strong().size(16.0));
    let ip = engine::server_ip(head)
        .map(|x| x.to_string())
        .unwrap_or_else(|| "не назначен".to_string());
    egui::Grid::new("iptv_about").num_columns(2).spacing([18.0, 6.0]).show(ui, |ui| {
        for (k, v) in [
            ("Головная станция", head.name.clone()),
            ("IP", ip),
            ("Пакет", cfg.package.clone()),
            ("Каналов", format!("{}", cfg.channels.iter().filter(|c| c.enabled).count())),
            ("Multicast", "239.0.0.0/24 : 1234".to_string()),
            ("CAS/DRM", if cfg.cas { "включён" } else { "выключен" }.to_string()),
            ("EPG", if cfg.epg { "включён" } else { "выключен" }.to_string()),
            ("RUTUBE", if cfg.rutube { "включён" } else { "выключен" }.to_string()),
        ] {
            ui.label(RichText::new(k).small().color(theme::muted()));
            ui.label(v);
            ui.end_row();
        }
    });
}

fn truncate_path(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("…{}", s.chars().rev().take(n).collect::<String>().chars().rev().collect::<String>()) }
}

fn player(
    ui: &mut egui::Ui,
    st: &mut super::device::DeviceUi,
    title: &str,
    subtitle: &str,
    live: bool,
    progress: f32,
    badge: &str,
    footer: &str,
    shift: u32,
    playing: bool,
) {
    // Видео приходит из фонового потока — просим egui перерисовывать кадры.
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    if let Some(v) = &mut st.video {
        v.poll(ui.ctx());
    }
    let texture = st.video.as_ref().and_then(|v| v.texture()).map(|t| (t.id(), t.size_vec2()));
    let err = st.video.as_ref().and_then(|v| v.error());

    let width = ui.available_width().min(720.0).max(320.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, width * 0.5625), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 8.0, Color32::from_rgb(6, 8, 12));

    if let Some((tex, size)) = texture {
        let scale = (rect.width() / size.x).min(rect.height() / size.y);
        let draw = egui::Rect::from_center_size(rect.center(), size * scale);
        p.image(
            tex,
            draw,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        // Заглушка только на время загрузки или ошибки.
        let frames = st.video.as_ref().map(|v| v.frames()).unwrap_or(0);
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            if err.is_some() { "НЕТ ВИДЕО".to_string() } else { format!("ЗАГРУЗКА ВИДЕО… кадров: {frames}") },
            FontId::proportional(18.0),
            theme::muted(),
        );
        if frames == 0 && err.is_none() {
            p.text(
                egui::pos2(rect.center().x, rect.center().y + 28.0),
                egui::Align2::CENTER_CENTER,
                truncate_path(&st.iptv_source, 80),
                FontId::proportional(11.0),
                theme::muted(),
            );
        }
        if let Some(e) = &err {
            p.text(
                egui::pos2(rect.center().x, rect.center().y + 30.0),
                egui::Align2::CENTER_CENTER,
                e,
                FontId::proportional(12.0),
                theme::err(),
            );
        }
    }

    // Верхняя плашка и нижняя строка не перекрывают видео полностью.
    p.rect_filled(
        egui::Rect::from_min_size(rect.min, Vec2::new(rect.width(), 98.0)),
        8.0,
        Color32::from_rgba_unmultiplied(0, 0, 0, 120),
    );
    let badge_rect = egui::Rect::from_min_size(rect.min + Vec2::new(14.0, 14.0), Vec2::new(72.0, 22.0));
    p.rect_filled(badge_rect, 4.0, if live { theme::accent() } else { theme::panel3() });
    p.text(
        badge_rect.center(),
        egui::Align2::CENTER_CENTER,
        badge,
        FontId::proportional(12.0),
        Color32::WHITE,
    );
    p.text(
        rect.left_top() + Vec2::new(16.0, 46.0),
        egui::Align2::LEFT_TOP,
        title,
        FontId::proportional(24.0),
        Color32::WHITE,
    );
    p.text(
        rect.left_top() + Vec2::new(16.0, 78.0),
        egui::Align2::LEFT_TOP,
        subtitle,
        FontId::proportional(13.0),
        theme::muted(),
    );

    let bar = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 16.0, rect.bottom() - 28.0),
        Vec2::new(rect.width() - 32.0, 5.0),
    );
    p.rect_filled(bar, 2.0, Color32::from_rgb(45, 50, 60));
    p.rect_filled(
        egui::Rect::from_min_size(bar.min, Vec2::new(bar.width() * progress / 100.0, bar.height())),
        2.0,
        theme::accent(),
    );
    let mode = if live {
        "прямой эфир".to_string()
    } else if shift > 0 {
        format!("архив · −{:02}:{:02}", shift / 60, shift % 60)
    } else {
        "RUTUBE · VOD".to_string()
    };
    p.text(
        egui::pos2(rect.left() + 16.0, rect.bottom() - 20.0),
        egui::Align2::LEFT_TOP,
        format!("{} · {}", footer, mode),
        FontId::proportional(11.0),
        theme::muted(),
    );
    p.text(
        egui::pos2(rect.right() - 16.0, rect.bottom() - 20.0),
        egui::Align2::RIGHT_TOP,
        if playing { "PLAY" } else { "PAUSE" },
        FontId::proportional(11.0),
        theme::muted(),
    );
}

fn program_now(n: u16, progress: f32) -> &'static str {
    let list = [
        "Новости", "Утро России", "Спорт сегодня", "Документальный фильм",
        "Детская программа", "Культура", "Музыка", "Кино",
    ];
    list[((n as usize + (progress / 25.0) as usize) % list.len())]
}

fn program_next(n: u16) -> &'static str {
    let list = [
        "Вечерний выпуск", "Премьера", "Аналитика", "Художественный фильм",
        "Научный фильм", "Концерт", "Новости", "Сериал",
    ];
    list[(n as usize + 3) % list.len()]
}
