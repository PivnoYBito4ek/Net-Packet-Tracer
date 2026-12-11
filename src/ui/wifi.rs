//! Защищённый беспроводной доступ: точка доступа и клиент.

use crate::engine;
use crate::model::*;
use egui::{Align, Layout, RichText};

use super::{theme, App};

fn sec_label(sec: &str) -> &'static str {
    match sec.to_lowercase().as_str() {
        "open" => "Открытая сеть",
        "wpa3" => "WPA3-SAE",
        _ => "WPA2-PSK",
    }
}

pub fn tab(app: &mut App, _st: &mut super::device::DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(dev) = app.topo.device(id).cloned() else {
        return;
    };
    if !dev.kind.has_wireless() {
        ui.label("У этого устройства нет Wi-Fi.");
        return;
    }
    if dev.kind.is_wireless_client() {
        client(app, ui, &dev);
    } else {
        admin(app, ui, &dev);
    }
}

fn security_row(ui: &mut egui::Ui, cfg: &mut WirelessCfg) {
    ui.horizontal(|ui| {
        ui.label("Защита:");
        for (key, label) in [("open", "Открытая"), ("wpa2", "WPA2-PSK"), ("wpa3", "WPA3-SAE")] {
            if ui
                .selectable_label(cfg.security.to_lowercase() == key, label)
                .clicked()
            {
                cfg.security = key.to_string();
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Пароль:");
        let open = cfg.security.to_lowercase() == "open";
        ui.add_enabled(
            !open,
            egui::TextEdit::singleline(&mut cfg.password)
                .password(true)
                .desired_width(220.0)
                .hint_text("не короче 8 символов"),
        );
        if open {
            ui.label(RichText::new("для открытой сети не требуется").small().color(theme::muted()));
        }
    });
}

fn admin(app: &mut App, ui: &mut egui::Ui, dev: &Device) {
    let mut cfg = dev.wireless.clone();
    let is_router = dev.kind.is_wireless_router();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if is_router { "WI-FI ROUTER" } else { "WI-FI AP" })
                .size(19.0)
                .strong()
                .color(theme::accent()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if cfg.enabled {
                ui.label(RichText::new("● РАДИО ВКЛ").color(theme::ok()).strong());
            } else {
                ui.label(RichText::new("● РАДИО ВЫКЛ").color(theme::err()).strong());
            }
        });
    });
    ui.label(
        RichText::new(if cfg.mode == "client-bridge" {
            "Media Bridge: устройство подключается к вышестоящей точке доступа, а его LAN-порты объединяются с беспроводным каналом в один мост. Проводной клиент за устройством получит адрес из сети маршрутизатора."
        } else {
            "Точка доступа: SSID, защита WPA2/WPA3 или открытая сеть, канал. Клиент подключается только при совпадении SSID и пароля."
        })
            .small()
            .color(theme::muted()),
    );
    ui.separator();

    ui.horizontal(|ui| {
        ui.label("Режим:");
        if ui
            .selectable_label(cfg.mode != "client-bridge", "Точка доступа")
            .clicked()
        {
            cfg.mode = "ap".to_string();
        }
        if ui
            .selectable_label(cfg.mode == "client-bridge", "Media Bridge (клиент-мост)")
            .on_hover_text("Устройство само подключается к вышестоящей сети по Wi-Fi и прозрачно прокидывает её в LAN-порты")
            .clicked()
        {
            cfg.mode = "client-bridge".to_string();
            cfg.enabled = true;
        }
    });

    if cfg.mode == "client-bridge" {
        match engine::wireless_peer(&app.topo, dev.id) {
            Some(peer) => {
                let up = app
                    .topo
                    .device(peer.ap)
                    .map(|a| a.name.clone())
                    .unwrap_or_default();
                ui.label(
                    RichText::new(format!("Мост активен: подключение к «{up}» · сигнал {}%", peer.signal))
                        .color(theme::ok()),
                );
            }
            None => {
                let reason = engine::wireless_block_reason(&app.topo, dev.id)
                    .unwrap_or_else(|| "нет подключения к вышестоящей сети".to_string());
                ui.label(RichText::new(reason).color(theme::err()));
            }
        }
    }

    ui.checkbox(&mut cfg.enabled, "Радио включено");
    ui.horizontal(|ui| {
        ui.label(if cfg.mode == "client-bridge" {
            "Вышестоящая сеть (SSID):"
        } else {
            "SSID:"
        });
        ui.add(egui::TextEdit::singleline(&mut cfg.ssid).desired_width(240.0));
    });
    security_row(ui, &mut cfg);
    if cfg.mode == "client-bridge" {
        ui.label(RichText::new("Пароль и режим защиты — от вышестоящей сети. Канал определяется точкой доступа наверх.").small().color(theme::muted()));
        ui.label(RichText::new("Сети поблизости (точки доступа):").small().strong());
        let mut ups: Vec<(&Device, u8)> = app
            .topo
            .devices
            .values()
            .filter(|d| {
                d.kind.is_ap()
                    && d.id != dev.id
                    && d.wireless.enabled
                    && d.wireless.mode != "client-bridge"
                    && !d.wireless.hidden
            })
            .map(|d| (d, engine::wireless_signal(dev.pos, d.pos)))
            .collect();
        ups.sort_by_key(|(_, s)| std::cmp::Reverse(*s));
        if ups.is_empty() {
            ui.label(RichText::new("Видимых точек доступа нет — укажите SSID вручную.").small().color(theme::muted()));
        } else {
            for (up, sig) in ups {
                let label = format!(
                    "{} · {} · сигнал {}%",
                    if up.wireless.ssid.is_empty() { "<без SSID>" } else { &up.wireless.ssid },
                    sec_label(&up.wireless.security),
                    sig
                );
                if ui.button(label).clicked() {
                    cfg.ssid = up.wireless.ssid.clone();
                    cfg.security = up.wireless.security.clone();
                    cfg.enabled = true;
                }
            }
        }
    } else {
        ui.horizontal(|ui| {
            ui.label("Канал:");
            ui.add(egui::DragValue::new(&mut cfg.channel).range(1..=165));
            ui.checkbox(&mut cfg.hidden, "Скрытая сеть (SSID не показывается в списке)");
        });
    }

    ui.separator();
    ui.label(RichText::new("Подключённые клиенты").strong());
    let clients = engine::wireless_clients_of(&app.topo, dev.id);
    if clients.is_empty() {
        ui.label(
            RichText::new("Пока никто не подключился. На ноутбуке откройте вкладку Wi-Fi, укажите эту SSID и пароль.")
                .small()
                .color(theme::muted()),
        );
    } else {
        for cid in clients {
            if let Some(c) = app.topo.device(cid) {
                let sig = engine::wireless_peer(&app.topo, cid).map(|p| p.signal).unwrap_or(0);
                let ip = engine::server_ip(c)
                    .map(|i| i.to_string())
                    .unwrap_or_else(|| "без IP".to_string());
                ui.label(format!("{} · {} · сигнал {}%", c.name, ip, sig));
            }
        }
    }

    if let Some(d) = app.topo.device_mut(dev.id) {
        d.wireless = cfg;
    }
}

fn client(app: &mut App, ui: &mut egui::Ui, dev: &Device) {
    let mut cfg = dev.wireless.clone();

    ui.horizontal(|ui| {
        ui.label(RichText::new("WI-FI КЛИЕНТ").size(19.0).strong().color(theme::accent()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            match engine::wireless_peer(&app.topo, dev.id) {
                Some(p) => {
                    let ap = engine::wireless_signal(dev.pos, app.topo.device(p.ap).map(|a| a.pos).unwrap_or(dev.pos));
                    let _ = ap;
                    ui.label(RichText::new("● ПОДКЛЮЧЕНО").color(theme::ok()).strong())
                }
                None => ui.label(RichText::new("○ НЕТ ПОДКЛЮЧЕНИЯ").color(theme::err()).strong()),
            };
        });
    });

    // Статус до правки полей (по сохранённой конфигурации устройства).
    match engine::wireless_peer(&app.topo, dev.id) {
        Some(peer) => {
            let ap_name = app
                .topo
                .device(peer.ap)
                .map(|a| a.name.clone())
                .unwrap_or_default();
            ui.label(
                RichText::new(format!("Подключено к «{ap_name}» · сигнал {}%", peer.signal))
                    .color(theme::ok()),
            );
        }
        None => {
            let reason = engine::wireless_block_reason(&app.topo, dev.id)
                .unwrap_or_else(|| "нет подключения".to_string());
            ui.label(RichText::new(reason).color(theme::err()));
        }
    }
    ui.separator();

    ui.checkbox(&mut cfg.enabled, "Беспроводной адаптер включён");
    ui.horizontal(|ui| {
        ui.label("Сеть (SSID):");
        ui.add(egui::TextEdit::singleline(&mut cfg.ssid).desired_width(240.0));
    });
    security_row(ui, &mut cfg);

    ui.separator();
    ui.label(RichText::new("Сети поблизости").strong());
    let mut aps: Vec<(&Device, u8)> = app
        .topo
        .devices
        .values()
        .filter(|d| d.kind.is_ap() && d.wireless.enabled && !d.wireless.hidden)
        .map(|d| (d, engine::wireless_signal(dev.pos, d.pos)))
        .collect();
    aps.sort_by_key(|(_, s)| std::cmp::Reverse(*s));
    if aps.is_empty() {
        ui.label(
            RichText::new("Видимых сетей нет. Проверьте, что радио точки доступа включено и сеть не скрыта.")
                .small()
                .color(theme::muted()),
        );
    } else {
        for (ap, sig) in aps {
            let lock = if ap.wireless.security.to_lowercase() == "open" {
                "открытая"
            } else {
                "защищена"
            };
            let label = format!(
                "{} · {} · {} · {}%",
                if ap.wireless.ssid.is_empty() { "<без SSID>" } else { &ap.wireless.ssid },
                sec_label(&ap.wireless.security),
                lock,
                sig
            );
            if ui.button(label).clicked() {
                cfg.ssid = ap.wireless.ssid.clone();
                cfg.security = ap.wireless.security.clone();
                cfg.enabled = true;
            }
        }
    }
    ui.label(
        RichText::new("Нажмите сеть, введите пароль этой сети и дождитесь статуса «Подключено». Скрытую сеть укажите вручную по SSID.")
            .small()
            .color(theme::muted()),
    );

    if let Some(d) = app.topo.device_mut(dev.id) {
        d.wireless = cfg;
    }
}
