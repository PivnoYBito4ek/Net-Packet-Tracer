//! Окно устройства: вкладки Physical / Config / Desktop / Services / CLI /
//! Attributes, приложения ПК и серверные сервисы.

use crate::engine;
use crate::model::*;
use egui::{Align, FontId, Layout, RichText, TextEdit, Vec2};
use std::net::Ipv4Addr;

use super::{theme, App};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DesktopApp {
    Menu,
    Browser,
    IpConfig,
    Email,
    Tftp,
    Cli,
    Wifi,
}

pub struct DeviceUi {
    pub dev: DevId,
    pub tab: usize,
    pub services_tab: usize,
    pub desk: DesktopApp,
    pub browser_url: String,
    pub browser_title: String,
    pub browser_body: String,
    pub browser_iot: bool,
    pub browser_err: Option<String>,
    pub ip_buf: String,
    pub mask_buf: String,
    pub gw_buf: String,
    pub dns_buf: String,
    pub ip_msg: String,
    pub email_to: String,
    pub email_subject: String,
    pub email_body: String,
    pub email_msg: String,
    pub dns_name: String,
    pub dns_ip: String,
    pub dhcp_net: String,
    pub dhcp_mask: String,
    pub dhcp_start: String,
    pub dhcp_size: String,
    pub dhcp_gw: String,
    pub dhcp_dns: String,
    pub http_body: String,
    pub http_path: String,
    pub tftp_name: String,
    pub tftp_body: String,
    pub ftp_name: String,
    pub ftp_body: String,
    pub aaa_user: String,
    pub aaa_pass: String,
    pub iot_server: Option<DevId>,
    pub iot_msg: String,
    pub thing_kind: usize,
    pub thing_name: String,
    pub thing_remote: bool,
    pub thing_msg: String,
    pub phone_target: String,
    pub phone_msg: String,
    pub pbx_num: String,
    pub pbx_ip: String,
    pub port_ips: Vec<(String, String)>,
    pub route_dest: String,
    pub route_mask: String,
    pub route_via: String,
    pub new_vlan: String,
    pub mgmt_vlan: String,
}

impl DeviceUi {
    pub fn new(app: &App, id: DevId) -> Self {
        let dev = app.topo.device(id);
        let ip = dev
            .and_then(|d| d.ports.first().and_then(|p| p.ip))
            .map(|n| n.addr.to_string())
            .unwrap_or_default();
        let mask = dev
            .and_then(|d| d.ports.first().and_then(|p| p.ip))
            .map(|n| prefix_to_mask(n.prefix))
            .unwrap_or_else(|| "255.255.255.0".to_string());
        let gw = dev
            .and_then(|d| d.gateway)
            .map(|x| x.to_string())
            .unwrap_or_default();
        let dns = dev
            .and_then(|d| d.dns)
            .map(|x| x.to_string())
            .unwrap_or_default();
        let (dhcp_net, dhcp_mask, dhcp_start, dhcp_size, dhcp_gw, dhcp_dns) = dev
            .map(|d| {
                (
                    format!("{}/{}", d.server.dhcp.network.network(), d.server.dhcp.network.prefix),
                    prefix_to_mask(d.server.dhcp.network.prefix),
                    d.server.dhcp.start.to_string(),
                    d.server.dhcp.size.to_string(),
                    d.server.dhcp.gateway.map(|x| x.to_string()).unwrap_or_default(),
                    d.server.dhcp.dns.map(|x| x.to_string()).unwrap_or_default(),
                )
            })
            .unwrap_or_default();
        let page = dev
            .and_then(|d| d.server.http.pages.first().cloned());
        let iot_server = dev.and_then(|d| d.iot.server);
        let thing_name = dev.map(|d| d.iot.thing.clone()).unwrap_or_default();
        let phone_target = String::new();
        Self {
            dev: id,
            tab: 0,
            services_tab: 0,
            desk: DesktopApp::Menu,
            browser_url: String::new(),
            browser_title: String::new(),
            browser_body: String::new(),
            browser_iot: false,
            browser_err: None,
            ip_buf: ip,
            mask_buf: mask,
            gw_buf: gw,
            dns_buf: dns,
            ip_msg: String::new(),
            email_to: String::new(),
            email_subject: String::new(),
            email_body: String::new(),
            email_msg: String::new(),
            dns_name: dev.map(|d| d.name.clone()).unwrap_or_default(),
            dns_ip: dev
                .and_then(|d| engine::server_ip(d))
                .map(|x| x.to_string())
                .unwrap_or_default(),
            dhcp_net,
            dhcp_mask,
            dhcp_start,
            dhcp_size,
            dhcp_gw,
            dhcp_dns,
            http_body: page.as_ref().map(|p| p.body.clone()).unwrap_or_default(),
            http_path: page
                .as_ref()
                .map(|p| p.path.clone())
                .unwrap_or_else(|| "index.html".to_string()),
            tftp_name: String::new(),
            tftp_body: String::new(),
            ftp_name: String::new(),
            ftp_body: String::new(),
            aaa_user: String::new(),
            aaa_pass: String::new(),
            iot_server,
            iot_msg: String::new(),
            thing_kind: 0,
            thing_name,
            thing_remote: dev.map(|d| d.iot.remote_control).unwrap_or(true),
            thing_msg: String::new(),
            phone_target,
            phone_msg: String::new(),
            pbx_num: String::new(),
            pbx_ip: String::new(),
            port_ips: dev
                .map(|d| {
                    d.ports
                        .iter()
                        .map(|p| {
                            (
                                p.ip.map(|n| n.addr.to_string()).unwrap_or_default(),
                                p.ip.map(|n| prefix_to_mask(n.prefix))
                                    .unwrap_or_else(|| "255.255.255.0".to_string()),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
            route_dest: String::new(),
            route_mask: String::new(),
            route_via: String::new(),
            new_vlan: "100".to_string(),
            mgmt_vlan: "1".to_string(),
        }
    }
}

fn prefix_to_mask(p: u8) -> String {
    let m = if p == 0 { 0u32 } else { u32::MAX << (32 - p.min(32) as u32) };
    Ipv4Addr::from(m).to_string()
}

fn mask_to_prefix(s: &str) -> Option<u8> {
    let ip = crate::model::parse_ip(s)?;
    let m = u32::from(ip);
    let ones = m.count_ones() as u8;
    if m.leading_ones() == ones as u32 {
        Some(ones)
    } else {
        None
    }
}

fn tabs_for(kind: DevKind) -> Vec<&'static str> {
    if matches!(kind, DevKind::Wep2ac | DevKind::Wep3ax | DevKind::Wep2acSmart | DevKind::WifiRouter) {
        vec!["Physical", "Config", "Wi-Fi", "NAT", "CLI", "Attributes"]
    } else if kind == DevKind::Pc || kind == DevKind::Laptop {
        let mut v = vec!["Physical", "Config", "Desktop"];
        if kind == DevKind::Laptop { v.push("Wi-Fi"); }
        v.push("Attributes");
        v
    } else if kind.is_server() {
        vec!["Physical", "Config", "Services", "Desktop", "Attributes"]
    } else if kind.is_router()
        || kind.is_switch()
        || kind.category() == Category::Wireless
    {
        vec!["Physical", "Config", "NAT", "CLI", "Attributes"]
    } else if kind.is_phone() || kind.is_pbx() {
        vec!["Physical", "Config", "GUI", "Call Manager"]
    } else if kind.is_iot_gateway() {
        vec!["Physical", "Config", "IoT", "Wi-Fi", "Attributes"]
    } else if kind.is_iot() {
        vec!["Physical", "Config", "Attributes"]
    } else if kind.is_wireless_client() {
        vec!["Physical", "Config", "Desktop", "Wi-Fi", "Attributes"]
    } else {
        vec!["Physical", "Config", "Desktop", "Attributes"]
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(id) = app.dev_window else {
        return;
    };
    let Some(mut st) = app.dev_ui.take() else {
        return;
    };
    if app.topo.device(id).is_none() {
        app.dev_window = None;
        return;
    }
    let dev = app.topo.device(id).cloned().unwrap();
    let tabs = tabs_for(dev.kind);
    let mut close = false;
    let title = format!("{} — {} ({})", dev.name, dev.model(), dev.kind.title_ru());
    egui::Window::new(title)
        .id(egui::Id::new(("device_window", id)))
        .default_size(Vec2::new(780.0, 580.0))
        .min_size(Vec2::new(620.0, 420.0))
        .resizable(true)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (i, t) in tabs.iter().enumerate() {
                    if ui.selectable_label(st.tab == i, *t).clicked() {
                        st.tab = i;
                        if *t == "CLI" {
                            app.cli_window = Some(id);
                        }
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Закрыть").clicked() {
                        close = true;
                    }
                    if ui.button("CLI").clicked() {
                        app.cli_window = Some(id);
                    }
                });
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt(("dev_scroll", id))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let name = tabs[st.tab.min(tabs.len() - 1)];
                    match name {
                        "Physical" => physical(app, &mut st, ui, id),
                        "Config" => config_tab(app, &mut st, ui, id),
                        "Desktop" => desktop(app, &mut st, ui, id),
                        "Services" => services(app, &mut st, ui, id),
                        "CLI" => cli_tab(app, ui, id),
                        "Wi-Fi" => super::wifi::tab(app, &mut st, ui, id),
                        "NAT" => nat_tab(app, &mut st, ui, id),
                        "Attributes" => attributes(app, ui, id),
                        "IoT" => iot_gateway_tab(app, &mut st, ui, id),
                        "GUI" => phone_gui(app, &mut st, ui, id),
                        "Call Manager" => call_manager(app, &mut st, ui, id),
                        _ => {}
                    }
                });
        });
    if close {
        app.dev_window = None;
    } else {
        app.dev_ui = Some(st);
    }
}

fn physical(app: &App, _st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id) else { return };
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(120.0, 90.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, 8.0, theme::panel3());
        super::icons::draw(ui.painter(), rect, d.kind, false, false, 1.4);
        ui.vertical(|ui| {
            ui.label(RichText::new(d.kind.title_ru()).strong().size(15.0));
            ui.label(format!("Модель: {}", d.model()));
            ui.label(format!("Имя: {}", d.name));
            ui.label(format!(
                "IP: {}",
                engine::server_ip(d)
                    .map(|x| x.to_string())
                    .unwrap_or_else(|| "не назначен".to_string())
            ));
        });
    });
    ui.add_space(8.0);
    ui.label(RichText::new("Порты").strong());
    egui::Grid::new(("phys_ports", id))
        .num_columns(5)
        .striped(true)
        .show(ui, |ui| {
            ui.label("Порт");
            ui.label("Среда");
            ui.label("Состояние");
            ui.label("IP / VLAN");
            ui.label("Подключение");
            ui.end_row();
            for (i, p) in d.ports.iter().enumerate() {
                ui.label(RichText::new(&p.name).monospace().size(11.0));
                ui.label(match p.media {
                    PortMedia::Copper => "медь",
                    PortMedia::Fiber => "оптика",
                    PortMedia::Wireless => "Wi-Fi",
                });
                ui.label(if !p.enabled {
                    RichText::new("down").color(theme::err())
                } else {
                    RichText::new("up").color(theme::ok())
                });
                let vlan = match &p.mode {
                    PortMode::Routed => p
                        .ip
                        .map(|n| format!("{}/{}", n.addr, n.prefix))
                        .unwrap_or_else(|| "routed".to_string()),
                    PortMode::Access(v) => format!("VLAN {v}"),
                    PortMode::Trunk { native, allowed } => {
                        format!("trunk {native}/{}", if allowed.is_empty() { "all".to_string() } else { vlan_list_str(allowed) })
                    }
                };
                ui.label(RichText::new(vlan).monospace().size(11.0));
                let peer = app
                    .topo
                    .links
                    .iter()
                    .find(|l| l.touches(id) && (l.a.dev == id && l.a.port == i || l.b.dev == id && l.b.port == i))
                    .and_then(|l| {
                        let other = if l.a.dev == id { l.b } else { l.a };
                        app.topo.device(other.dev).map(|x| format!("{}:{}", x.name, x.ports[other.port].name))
                    })
                    .unwrap_or_else(|| "—".to_string());
                ui.label(RichText::new(peer).monospace().size(11.0));
                ui.end_row();
            }
        });
}

fn config_tab(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    ui.add_space(6.0);
    egui::Grid::new(("cfg", id)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label("Имя устройства");
        let mut name = d.name.clone();
        if ui.add(TextEdit::singleline(&mut name).desired_width(220.0)).changed() {
            if let Some(x) = app.topo.device_mut(id) {
                x.name = name;
            }
            app.dirty = true;
        }
        ui.end_row();
        ui.label("Модель");
        ui.label(d.model());
        ui.end_row();
    });

    if d.kind.is_computer()
        || d.kind.is_phone()
        || d.kind.is_iot()
        || d.kind.is_iot_gateway()
        || d.kind.category() == Category::Wireless
    {
        ui.add_space(8.0);
        ui.label(RichText::new("IP-конфигурация").strong());
        egui::Grid::new(("ipcfg", id)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("IP-адрес");
            ui.add(TextEdit::singleline(&mut st.ip_buf).desired_width(140.0));
            ui.end_row();
            ui.label("Маска");
            ui.add(TextEdit::singleline(&mut st.mask_buf).desired_width(140.0));
            ui.end_row();
            ui.label("Шлюз");
            ui.add(TextEdit::singleline(&mut st.gw_buf).desired_width(140.0));
            ui.end_row();
            ui.label("DNS");
            ui.add(TextEdit::singleline(&mut st.dns_buf).desired_width(140.0));
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button("Применить").clicked() {
                match apply_static(app, id, st) {
                    Ok(m) => st.ip_msg = m,
                    Err(e) => st.ip_msg = e,
                }
            }
            if ui.button("Получить по DHCP").clicked() {
                match engine::dhcp_assign(&mut app.topo, id) {
                    Ok(m) => {
                        st.ip_msg = m;
                        app.dirty = true;
                        app.log_line("DHCP: адрес получен".to_string());
                        refresh_ip_fields(app, st, id);
                    }
                    Err(e) => st.ip_msg = format!("DHCP: {e}"),
                }
            }
        });
        if !st.ip_msg.is_empty() {
            ui.label(RichText::new(&st.ip_msg).size(12.0).color(theme::muted()));
        }
    }

    if d.kind.is_router() || d.kind.is_switch() {
        quick_network_config(app, st, ui, id, &d);
    }
}

fn refresh_ip_fields(app: &App, st: &mut DeviceUi, id: DevId) {
    if let Some(d) = app.topo.device(id) {
        if let Some(n) = d.ports.first().and_then(|p| p.ip) {
            st.ip_buf = n.addr.to_string();
            st.mask_buf = prefix_to_mask(n.prefix);
        }
        st.gw_buf = d.gateway.map(|x| x.to_string()).unwrap_or_default();
        st.dns_buf = d.dns.map(|x| x.to_string()).unwrap_or_default();
    }
}

fn apply_static(app: &mut App, id: DevId, st: &DeviceUi) -> Result<String, String> {
    let ip = crate::model::parse_ip(&st.ip_buf).ok_or("Неверный IP-адрес")?;
    let prefix = mask_to_prefix(&st.mask_buf).ok_or("Неверная маска")?;
    let gw = if st.gw_buf.trim().is_empty() {
        None
    } else {
        Some(crate::model::parse_ip(&st.gw_buf).ok_or("Неверный шлюз")?)
    };
    let dns = if st.dns_buf.trim().is_empty() {
        None
    } else {
        Some(crate::model::parse_ip(&st.dns_buf).ok_or("Неверный DNS")?)
    };
    if let Some(d) = app.topo.device_mut(id) {
        if let Some(p) = d.ports.first_mut() {
            p.ip = Some(Ipv4Net::new(ip, prefix));
        }
        d.gateway = gw;
        d.dns = dns;
    }
    app.dirty = true;
    Ok(format!("Применено: {ip}/{prefix}"))
}

fn desktop(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    match st.desk {
        DesktopApp::Menu => {
            ui.add_space(6.0);
            ui.label(RichText::new("Рабочий стол").strong().size(16.0));
            ui.add_space(6.0);
            let apps: Vec<(&str, &str, DesktopApp)> = if d.kind.is_server() {
                vec![
                    (">_", "Командная строка", DesktopApp::Cli),
                    ("www", "Браузер", DesktopApp::Browser),
                ]
            } else {
                vec![
                    (">_", "Командная строка", DesktopApp::Cli),
                    ("www", "Браузер", DesktopApp::Browser),
                    ("Wi-Fi", "Wi-Fi", DesktopApp::Wifi),
                    ("IP", "IP-конфигурация", DesktopApp::IpConfig),
                    ("@", "Почта", DesktopApp::Email),
                    ("FTP", "TFTP", DesktopApp::Tftp),
                ]
            };
            egui::Grid::new(("desk_apps", id)).num_columns(3).spacing([18.0, 14.0]).show(ui, |ui| {
                for (i, (icon, name, app_kind)) in apps.iter().enumerate() {
                    ui.vertical(|ui| {
                        let b = ui.add_sized(
                            Vec2::new(120.0, 74.0),
                            egui::Button::new(
                                RichText::new(*icon)
                                    .monospace()
                                    .size(20.0)
                                    .color(theme::muted()),
                            ),
                        );
                        if b.clicked() {
                            match *app_kind {
                                DesktopApp::Cli => {
                                    app.cli_window = Some(id);
                                }
                                DesktopApp::Wifi => {
                                    st.tab = tabs_for(d.kind)
                                        .iter()
                                        .position(|t| *t == "Wi-Fi")
                                        .unwrap_or(0);
                                    st.desk = DesktopApp::Menu;
                                }
                                _ => st.desk = *app_kind,
                            }
                        }
                        ui.label(RichText::new(*name).size(12.0));
                    });
                    if (i + 1) % 3 == 0 {
                        ui.end_row();
                    }
                }
            });
        }
        DesktopApp::Browser => browser(app, st, ui, id),
        DesktopApp::IpConfig => {
            ui.horizontal(|ui| {
                if ui.button("← Назад").clicked() {
                    st.desk = DesktopApp::Menu;
                }
                ui.label(RichText::new("IP Configuration").strong());
            });
            ui.separator();
            egui::Grid::new(("ipcfg2", id)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("IP-адрес");
                ui.add(TextEdit::singleline(&mut st.ip_buf).desired_width(150.0));
                ui.end_row();
                ui.label("Маска");
                ui.add(TextEdit::singleline(&mut st.mask_buf).desired_width(150.0));
                ui.end_row();
                ui.label("Шлюз");
                ui.add(TextEdit::singleline(&mut st.gw_buf).desired_width(150.0));
                ui.end_row();
                ui.label("DNS");
                ui.add(TextEdit::singleline(&mut st.dns_buf).desired_width(150.0));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.button("Применить").clicked() {
                    st.ip_msg = apply_static(app, id, st).unwrap_or_else(|e| e);
                }
                if ui.button("DHCP").clicked() {
                    match engine::dhcp_assign(&mut app.topo, id) {
                        Ok(m) => {
                            st.ip_msg = m;
                            app.dirty = true;
                            refresh_ip_fields(app, st, id);
                        }
                        Err(e) => st.ip_msg = format!("DHCP: {e}"),
                    }
                }
            });
            if !st.ip_msg.is_empty() {
                ui.label(st.ip_msg.clone());
            }
        }
        DesktopApp::Email => email_app(app, st, ui, id),
        DesktopApp::Tftp => tftp_app(app, st, ui, id),
        DesktopApp::Cli => {
            app.cli_window = Some(id);
            st.desk = DesktopApp::Menu;
        }
        DesktopApp::Wifi => {
            st.tab = tabs_for(d.kind)
                .iter()
                .position(|t| *t == "Wi-Fi")
                .unwrap_or(0);
            st.desk = DesktopApp::Menu;
        }
    }
}

fn browser(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    ui.horizontal(|ui| {
        if ui.button("←").clicked() {
            st.desk = DesktopApp::Menu;
            st.browser_err = None;
            return;
        }
        ui.label("URL:");
        ui.add(TextEdit::singleline(&mut st.browser_url).desired_width(300.0).hint_text("http://server/"));
        if ui.button("Перейти").clicked() {
            let url = if st.browser_url.trim().is_empty() {
                "http://server/".to_string()
            } else {
                st.browser_url.trim().to_string()
            };
            match engine::http_get(&app.topo, id, &url) {
                Ok(page) => {
                    st.browser_title = page.title;
                    st.browser_body = page.body;
                    st.browser_iot = page.iot;
                    st.browser_err = None;
                }
                Err(e) => {
                    st.browser_err = Some(e);
                    st.browser_title.clear();
                    st.browser_body.clear();
                    st.browser_iot = false;
                }
            }
        }
        if ui.button("IoT-страница").clicked() {
            if let Some(ip) = app.topo.device(id).and_then(engine::server_ip) {
                let _ = ip;
            }
            st.browser_url = "http://server/iot".to_string();
        }
    });
    ui.separator();
    if let Some(e) = &st.browser_err {
        ui.label(RichText::new(e).color(theme::err()));
        return;
    }
    if st.browser_body.is_empty() {
        ui.label(
            RichText::new("Введите адрес сервера и нажмите «Перейти».\n\
            Имя должно разрешаться через DNS (или используйте IP).")
                .color(theme::muted()),
        );
        return;
    }
    ui.label(RichText::new(&st.browser_title).strong().size(15.0));
    ui.add_space(4.0);
    for line in st.browser_body.lines() {
        ui.label(RichText::new(line).monospace().size(12.0));
    }
    if st.browser_iot {
        ui.add_space(8.0);
        ui.label(RichText::new("Управление устройствами").strong());
        let server = app
            .topo
            .devices
            .values()
            .find(|d| engine::is_service_server(d) && d.server.iot.enabled)
            .map(|d| d.id);
        if let Some(srv) = server {
            let devices = engine::iot_devices_of(&app.topo, srv);
            for dev_id in devices {
                if let Some(d) = app.topo.device(dev_id).cloned() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{} — {}", d.name, d.iot.state));
                        if ui.button("Переключить").clicked() {
                            match engine::iot_toggle(&mut app.topo, dev_id) {
                                Ok(m) => app.log_line(m),
                                Err(e) => app.log_line(format!("IoT: {e}")),
                            }
                        }
                    });
                }
            }
        }
    }
}

fn email_app(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    ui.horizontal(|ui| {
        if ui.button("← Назад").clicked() {
            st.desk = DesktopApp::Menu;
        }
        ui.label(RichText::new("Email").strong());
    });
    ui.separator();
    let domain = app
        .topo
        .devices
        .values()
        .find(|d| d.server.email.enabled)
        .map(|d| d.server.email.domain.clone())
        .unwrap_or_else(|| "nts.local".to_string());
    ui.label(format!("Учётная запись: {}@{}", app.topo.device(id).map(|d| d.name.clone()).unwrap_or_default(), domain));
    egui::Grid::new(("mail", id)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label("Кому");
        ui.add(TextEdit::singleline(&mut st.email_to).desired_width(280.0).hint_text("user@nts.local"));
        ui.end_row();
        ui.label("Тема");
        ui.add(TextEdit::singleline(&mut st.email_subject).desired_width(280.0));
        ui.end_row();
        ui.label("Текст");
        ui.add(TextEdit::multiline(&mut st.email_body).desired_width(280.0).desired_rows(3));
        ui.end_row();
    });
    if ui.button("Отправить").clicked() {
        st.email_msg = match engine::send_email(
            &mut app.topo,
            id,
            &st.email_to,
            &st.email_subject,
            &st.email_body,
        ) {
            Ok(m) => m,
            Err(e) => e,
        };
    }
    if !st.email_msg.is_empty() {
        ui.label(st.email_msg.clone());
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Входящие").strong());
    for m in engine::device_mail(&app.topo, id) {
        ui.label(
            RichText::new(format!("• {} — {} (от {})", m.subject, m.to, m.from))
                .size(12.0),
        );
        if !m.body.is_empty() {
            ui.label(RichText::new(&m.body).size(11.0).color(theme::muted()));
        }
    }
}

fn tftp_app(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    ui.horizontal(|ui| {
        if ui.button("← Назад").clicked() {
            st.desk = DesktopApp::Menu;
        }
        ui.label(RichText::new("TFTP-клиент").strong());
    });
    ui.separator();
    let servers: Vec<(DevId, String)> = app
        .topo
        .devices
        .values()
        .filter(|d| d.server.tftp.enabled)
        .map(|d| (d.id, d.name.clone()))
        .collect();
    if servers.is_empty() {
        ui.label("Нет серверов с включённым TFTP.");
        return;
    }
    for (sid, name) in &servers {
        ui.label(RichText::new(name).strong());
        let files = app
            .topo
            .device(*sid)
            .map(|d| d.server.tftp.files.clone())
            .unwrap_or_default();
        for (fname, body) in files {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&fname).monospace());
                if ui.button("Скачать").clicked() {
                    st.tftp_name = fname.clone();
                    st.tftp_body = body.clone();
                }
            });
        }
    }
    ui.separator();
    ui.label("Файл для отправки:");
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut st.tftp_name).desired_width(180.0).hint_text("config.txt"));
        if ui.button("Загрузить на сервер").clicked() {
            if let Some((sid, _)) = servers.first() {
                if let Some(s) = app.topo.device_mut(*sid) {
                    s.server
                        .tftp
                        .files
                        .push((st.tftp_name.clone(), st.tftp_body.clone()));
                }
                app.dirty = true;
            }
        }
    });
    ui.add(TextEdit::multiline(&mut st.tftp_body).desired_width(f32::INFINITY).desired_rows(5));
}

fn nat_tab(app: &mut App, _st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(dev) = app.topo.device(id).cloned() else {
        return;
    };
    if !(dev.kind.is_router() || dev.kind.is_wireless_router()) {
        ui.label("NAT настраивается на маршрутизаторе.");
        return;
    }
    let mut cfg = dev.nat.clone();
    ui.label(RichText::new("NAT (PAT)").size(17.0).strong());
    ui.label(
        RichText::new("Внутренние адреса заменяются на внешний IP исходящего интерфейса с портом трансляции. Ответ возвращается по таблице сессий, входящие пакеты без сессии отбрасываются.")
            .small()
            .color(theme::muted()),
    );
    ui.separator();
    ui.checkbox(&mut cfg.enabled, "NAT включён (PAT с перегрузкой по портам)");

    let mut ifaces: Vec<String> = dev.ports.iter().map(|p| p.name.clone()).collect();
    for v in dev.vlans.keys() {
        ifaces.push(format!("vlan{v}"));
    }
    ui.label(RichText::new("Внутренний интерфейс (inside):").small().strong());
    egui::ScrollArea::vertical()
        .id_salt(("nat_inside_list", id))
        .max_height(90.0)
        .show(ui, |ui| {
            for name in &ifaces {
                if ui.selectable_label(cfg.inside == *name, name).clicked() {
                    cfg.inside = name.clone();
                }
            }
        });
    ui.label(RichText::new("Внешний интерфейс (outside):").small().strong());
    egui::ScrollArea::vertical()
        .id_salt(("nat_outside_list", id))
        .max_height(90.0)
        .show(ui, |ui| {
            for name in &ifaces {
                if ui.selectable_label(cfg.outside == *name, name).clicked() {
                    cfg.outside = name.clone();
                }
            }
        });

    ui.separator();
    let inside_ip = if cfg.inside.is_empty() {
        "—".to_string()
    } else {
        dev.iface_ip(&cfg.inside).map(|n| n.to_string()).unwrap_or_else(|| "IP не назначен".to_string())
    };
    let outside_ip = if cfg.outside.is_empty() {
        "—".to_string()
    } else {
        dev.iface_ip(&cfg.outside).map(|n| n.addr.to_string()).unwrap_or_else(|| "IP не назначен".to_string())
    };
    ui.label(format!("Inside: {} ({inside_ip})", if cfg.inside.is_empty() { "не выбран" } else { &cfg.inside }));
    ui.label(format!("Outside: {} ({outside_ip})", if cfg.outside.is_empty() { "не выбран" } else { &cfg.outside }));
    ui.label(
        RichText::new("Проверка: ping с клиента LAN на сервер снаружи — в PDU появится строка NAT PAT с портом; ping снаружи на LAN-адрес будет отброшен.")
            .small()
            .color(theme::muted()),
    );

    if let Some(d) = app.topo.device_mut(id) {
        d.nat = cfg;
    }
}

fn services(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let tabs = ["DHCP", "DNS", "HTTP", "TFTP", "Email", "FTP", "NTP", "AAA", "IoT"];
    ui.horizontal_wrapped(|ui| {
        for (i, t) in tabs.iter().enumerate() {
            if ui.selectable_label(st.services_tab == i, *t).clicked() {
                st.services_tab = i;
            }
        }
    });
    ui.separator();
    match st.services_tab {
        0 => dhcp_service(app, st, ui, id),
        1 => dns_service(app, st, ui, id),
        2 => http_service(app, st, ui, id),
        3 => tftp_service(app, st, ui, id),
        4 => email_service(app, ui, id),
        5 => ftp_service(app, st, ui, id),
        6 => ntp_service(app, ui, id),
        7 => aaa_service(app, st, ui, id),
        _ => iot_service(app, st, ui, id),
    }
}

fn dhcp_service(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    let mut en = d.server.dhcp.enabled;
    if ui.checkbox(&mut en, "Включить DHCP-сервис").changed() {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.dhcp.enabled = en;
        }
        app.dirty = true;
    }
    ui.add_space(4.0);
    ui.label(RichText::new("Пул адресов").strong());
    egui::Grid::new(("dhcp", id)).num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
        ui.label("Сеть (CIDR)");
        ui.add(TextEdit::singleline(&mut st.dhcp_net).desired_width(180.0).hint_text("192.168.1.0/24"));
        ui.end_row();
        ui.label("Маска");
        ui.add(TextEdit::singleline(&mut st.dhcp_mask).desired_width(180.0));
        ui.end_row();
        ui.label("Первый адрес");
        ui.add(TextEdit::singleline(&mut st.dhcp_start).desired_width(180.0));
        ui.end_row();
        ui.label("Размер пула");
        ui.add(TextEdit::singleline(&mut st.dhcp_size).desired_width(180.0));
        ui.end_row();
        ui.label("Шлюз");
        ui.add(TextEdit::singleline(&mut st.dhcp_gw).desired_width(180.0));
        ui.end_row();
        ui.label("DNS");
        ui.add(TextEdit::singleline(&mut st.dhcp_dns).desired_width(180.0));
        ui.end_row();
    });
    if ui.button("Применить пул").clicked() {
        if let Some(x) = app.topo.device_mut(id) {
            if let Some(net) = parse_cidr(&st.dhcp_net) {
                x.server.dhcp.network = net;
            }
            if let Some(p) = mask_to_prefix(&st.dhcp_mask) {
                x.server.dhcp.network.prefix = p;
            }
            if let Some(ip) = crate::model::parse_ip(&st.dhcp_start) {
                x.server.dhcp.start = ip;
            }
            if let Ok(sz) = st.dhcp_size.trim().parse::<u16>() {
                x.server.dhcp.size = sz.max(1);
            }
            x.server.dhcp.gateway = crate::model::parse_ip(&st.dhcp_gw);
            x.server.dhcp.dns = crate::model::parse_ip(&st.dhcp_dns);
        }
        app.dirty = true;
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Аренды").strong());
    if d.server.dhcp.leases.is_empty() {
        ui.label("Аренд пока нет.");
    }
    for (mac, ip) in &d.server.dhcp.leases {
        ui.label(RichText::new(format!("{mac} → {ip}")).monospace().size(11.0));
    }
}

fn parse_cidr(s: &str) -> Option<Ipv4Net> {
    let (ip, p) = s.split_once('/')?;
    let addr = crate::model::parse_ip(ip)?;
    let prefix: u8 = p.parse().ok()?;
    Some(Ipv4Net::new(addr, prefix))
}

fn dns_service(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    let mut en = d.server.dns.enabled;
    if ui.checkbox(&mut en, "Включить DNS-сервис").changed() {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.dns.enabled = en;
        }
        app.dirty = true;
    }
    ui.add_space(4.0);
    ui.label(
        RichText::new("DNS-запись имени IoT-сервера обязательна для регистрации вещей.")
            .size(12.0)
            .color(theme::muted()),
    );
    egui::Grid::new(("dns", id)).num_columns(3).spacing([8.0, 5.0]).show(ui, |ui| {
        ui.label("Имя");
        ui.add(TextEdit::singleline(&mut st.dns_name).desired_width(180.0));
        ui.label("IP");
        ui.end_row();
        ui.add(TextEdit::singleline(&mut st.dns_ip).desired_width(180.0));
        if ui.button("Добавить").clicked() {
            if let Some(ip) = crate::model::parse_ip(&st.dns_ip) {
                if let Some(x) = app.topo.device_mut(id) {
                    x.server.dns.records.push((st.dns_name.clone(), ip));
                    x.server.dns.enabled = true;
                }
                app.dirty = true;
            }
        }
        ui.end_row();
    });
    ui.add_space(6.0);
    for (name, ip) in d.server.dns.records.clone() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{name} → {ip}")).monospace().size(11.0));
            if ui.small_button("×").clicked() {
                if let Some(x) = app.topo.device_mut(id) {
                    x.server.dns.records.retain(|(n, _)| n != &name);
                }
                app.dirty = true;
            }
        });
    }
    if ui.button("Добавить запись для этого сервера").clicked() {
        let name = d.name.clone();
        if let Some(ip) = engine::server_ip(&d) {
            if let Some(x) = app.topo.device_mut(id) {
                if !x.server.dns.records.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                    x.server.dns.records.push((name, ip));
                }
                x.server.dns.enabled = true;
            }
            app.dirty = true;
        }
    }
}

fn http_service(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    let mut en = d.server.http.enabled;
    if ui.checkbox(&mut en, "Включить HTTP").changed() {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.http.enabled = en;
        }
        app.dirty = true;
    }
    let mut https = d.server.http.https;
    if ui.checkbox(&mut https, "HTTPS").changed() {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.http.https = https;
        }
        app.dirty = true;
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Путь:");
        ui.add(TextEdit::singleline(&mut st.http_path).desired_width(160.0));
        if ui.button("Сохранить страницу").clicked() {
            if let Some(x) = app.topo.device_mut(id) {
                if let Some(p) = x
                    .server
                    .http
                    .pages
                    .iter_mut()
                    .find(|p| p.path == st.http_path)
                {
                    p.body = st.http_body.clone();
                } else {
                    x.server.http.pages.push(WebPage {
                        path: st.http_path.clone(),
                        title: st.http_path.clone(),
                        body: st.http_body.clone(),
                    });
                }
                x.server.http.enabled = true;
            }
            app.dirty = true;
        }
    });
    ui.add(
        TextEdit::multiline(&mut st.http_body)
            .desired_width(f32::INFINITY)
            .desired_rows(10)
            .code_editor(),
    );
    ui.label(
        RichText::new("Страница доступна в браузере: http://<имя сервера>/<путь>")
            .size(12.0)
            .color(theme::muted()),
    );
}

fn tftp_service(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    let mut en = d.server.tftp.enabled;
    if ui.checkbox(&mut en, "Включить TFTP").changed() {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.tftp.enabled = en;
        }
        app.dirty = true;
    }
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut st.tftp_name).desired_width(160.0).hint_text("имя файла"));
        if ui.button("Добавить файл").clicked() {
            if let Some(x) = app.topo.device_mut(id) {
                x.server
                    .tftp
                    .files
                    .push((st.tftp_name.clone(), st.tftp_body.clone()));
                x.server.tftp.enabled = true;
            }
            app.dirty = true;
        }
    });
    ui.add(TextEdit::multiline(&mut st.tftp_body).desired_width(f32::INFINITY).desired_rows(4));
    for (name, _) in d.server.tftp.files.clone() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&name).monospace().size(11.0));
            if ui.small_button("×").clicked() {
                if let Some(x) = app.topo.device_mut(id) {
                    x.server.tftp.files.retain(|(n, _)| n != &name);
                }
                app.dirty = true;
            }
        });
    }
}

fn email_service(app: &mut App, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    let mut en = d.server.email.enabled;
    if ui.checkbox(&mut en, "Включить Email").changed() {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.email.enabled = en;
        }
        app.dirty = true;
    }
    ui.label(format!("Домен: {}", d.server.email.domain));
    ui.label(RichText::new("Пользователи").strong());
    for u in &d.server.email.users {
        ui.label(RichText::new(u).monospace().size(11.0));
    }
    ui.label(RichText::new("Письма").strong());
    if d.server.email.messages.is_empty() {
        ui.label("Писем нет.");
    }
    for m in &d.server.email.messages {
        ui.label(
            RichText::new(format!("#{} {} → {}: {}", m.id, m.from, m.to, m.subject))
                .size(11.0),
        );
    }
}

fn ftp_service(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    let mut en = d.server.ftp.enabled;
    if ui.checkbox(&mut en, "Включить FTP").changed() {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.ftp.enabled = en;
        }
        app.dirty = true;
    }
    ui.label(format!("Логин: {} / {}", d.server.ftp.username, d.server.ftp.password));
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut st.ftp_name).desired_width(160.0).hint_text("файл"));
        if ui.button("Добавить файл").clicked() {
            if let Some(x) = app.topo.device_mut(id) {
                x.server
                    .ftp
                    .files
                    .push((st.ftp_name.clone(), st.ftp_body.clone()));
                x.server.ftp.enabled = true;
            }
            app.dirty = true;
        }
    });
    for (name, _) in d.server.ftp.files.clone() {
        ui.label(RichText::new(&name).monospace().size(11.0));
    }
}

fn ntp_service(app: &mut App, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    let mut en = d.server.ntp.enabled;
    if ui.checkbox(&mut en, "Включить NTP").changed() {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.ntp.enabled = en;
        }
        app.dirty = true;
    }
    if ui.button("Синхронизировать время у клиентов").clicked() {
        app.log_line("NTP: время синхронизировано".to_string());
    }
}

fn aaa_service(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    let mut en = d.server.aaa.enabled;
    if ui.checkbox(&mut en, "Включить AAA").changed() {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.aaa.enabled = en;
        }
        app.dirty = true;
    }
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut st.aaa_user).desired_width(120.0).hint_text("логин"));
        ui.add(TextEdit::singleline(&mut st.aaa_pass).desired_width(120.0).hint_text("пароль"));
        if ui.button("Добавить").clicked() {
            if let Some(x) = app.topo.device_mut(id) {
                x.server
                    .aaa
                    .users
                    .push((st.aaa_user.clone(), st.aaa_pass.clone()));
                x.server.aaa.enabled = true;
            }
            app.dirty = true;
        }
    });
    for (u, _) in &d.server.aaa.users {
        ui.label(RichText::new(u).monospace().size(11.0));
    }
}

fn iot_service(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    let mut en = d.server.iot.enabled;
    if ui.checkbox(&mut en, "Включить IoT-сервис").changed() {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.iot.enabled = en;
        }
        app.dirty = true;
    }
    let mut api = d.server.iot.remote_api;
    if ui
        .checkbox(&mut api, "Remote Control API")
        .on_hover_text("В CPT 9.0.0 Remote Control API ограничен")
        .changed()
    {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.iot.remote_api = api;
        }
        app.dirty = true;
    }
    ui.label(
        RichText::new("В CPT 9.0.0 Remote Control API ограничен: управление доступно только для поддерживаемых Thing-типов.")
            .size(11.0)
            .color(theme::muted()),
    );
    ui.add_space(6.0);
    ui.label(
        RichText::new("Для регистрации добавьте DNS-запись имени сервера и включите DNS.")
            .size(12.0)
            .color(theme::accent()),
    );
    let name = d.name.clone();
    if let Some(ip) = engine::server_ip(&d) {
        let has = app
            .topo
            .devices
            .values()
            .any(|s| s.server.dns.enabled && s.server.dns.records.iter().any(|(n, i)| n.eq_ignore_ascii_case(&name) && *i == ip));
        if has {
            ui.label(RichText::new(format!("DNS: {name} → {ip} — запись есть")).color(theme::ok()));
        } else {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("DNS: нет записи {name} → {ip}")).color(theme::err()));
                if ui.button("Добавить на DNS-сервере").clicked() {
                    let dns_srv = app
                        .topo
                        .devices
                        .values()
                        .find(|s| engine::is_service_server(s) && s.server.dns.enabled && s.id != id)
                        .map(|s| s.id);
                    if let Some(dns_id) = dns_srv {
                        if let Some(x) = app.topo.device_mut(dns_id) {
                            x.server.dns.records.push((name.clone(), ip));
                        }
                        app.dirty = true;
                    }
                }
            });
        }
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Thing Editor").strong());
    ui.label(
        RichText::new("Добавление вещей: палитра IoT → подключите к сети → зарегистрируйте здесь.")
            .size(11.0)
            .color(theme::muted()),
    );
    let unregistered: Vec<DevId> = app
        .topo
        .devices
        .values()
        .filter(|x| x.kind.is_iot() && x.iot.server != Some(id))
        .map(|x| x.id)
        .collect();
    for dev_id in unregistered {
        if let Some(x) = app.topo.device(dev_id).cloned() {
            ui.horizontal(|ui| {
                ui.label(format!("{} ({})", x.name, x.kind.model()));
                if ui.button("Зарегистрировать").clicked() {
                    match engine::iot_register(&mut app.topo, dev_id, id) {
                        Ok(()) => {
                            app.log_line(format!("{} зарегистрирован", x.name));
                            app.dirty = true;
                        }
                        Err(e) => st.iot_msg = e,
                    }
                }
            });
        }
    }
    if !st.iot_msg.is_empty() {
        ui.label(RichText::new(&st.iot_msg).color(theme::err()));
    }
    ui.add_space(6.0);
    ui.label(RichText::new("Зарегистрированные устройства").strong());
    for dev_id in engine::iot_devices_of(&app.topo, id) {
        if let Some(x) = app.topo.device(dev_id).cloned() {
            ui.horizontal(|ui| {
                ui.label(format!("{} — {}", x.name, x.iot.state));
                if ui.button("Вкл/выкл").clicked() {
                    match engine::iot_toggle(&mut app.topo, dev_id) {
                        Ok(m) => app.log_line(m),
                        Err(e) => app.log_line(format!("IoT: {e}")),
                    }
                }
                if ui.button("Свойства").clicked() {
                    st.iot_server = Some(dev_id);
                }
            });
        }
    }
    if let Some(sel) = st.iot_server {
        if let Some(x) = app.topo.device(sel).cloned() {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("Свойства: {}", x.name)).strong());
            ui.horizontal(|ui| {
                ui.label("Thing:");
                let mut t = x.iot.thing.clone();
                if ui.add(TextEdit::singleline(&mut t).desired_width(200.0)).changed() {
                    if let Some(y) = app.topo.device_mut(sel) {
                        y.iot.thing = t;
                    }
                    app.dirty = true;
                }
            });
            let mut rc = x.iot.remote_control;
            if ui.checkbox(&mut rc, "Remote Control").changed() {
                if let Some(y) = app.topo.device_mut(sel) {
                    y.iot.remote_control = rc;
                }
                app.dirty = true;
            }
        }
    }
}

fn iot_gateway_tab(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    ui.add_space(4.0);
    ui.label(
        RichText::new("Home Gateway: точка регистрации IoT-устройств")
            .strong()
            .size(15.0),
    );
    ui.label(
        RichText::new("Схема: устройство → шлюз/сервер → клиент управления (браузер).")
            .size(12.0)
            .color(theme::muted()),
    );
    let name = d.name.clone();
    let mut en = d.server.iot.enabled;
    if ui.checkbox(&mut en, "Принимать регистрацию").changed() {
        if let Some(x) = app.topo.device_mut(id) {
            x.server.iot.enabled = en;
        }
        app.dirty = true;
    }
    if let Some(ip) = engine::server_ip(&d) {
        ui.label(format!("IP шлюза: {ip}"));
        let dns_ok = engine::dns_lookup(&app.topo, &name) == Some(ip);
        ui.label(if dns_ok {
            RichText::new(format!("DNS: {name} → {ip} OK")).color(theme::ok())
        } else {
            RichText::new(format!("DNS: добавьте запись {name} → {ip}")).color(theme::err())
        });
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Зарегистрированные вещи").strong());
    let list = engine::iot_devices_of(&app.topo, id);
    if list.is_empty() {
        ui.label("Пока ни одна вещь не зарегистрирована.");
    }
    for dev_id in list {
        if let Some(x) = app.topo.device(dev_id).cloned() {
            ui.horizontal(|ui| {
                ui.label(format!("{} — {}", x.name, x.iot.state));
                if ui.button("Переключить").clicked() {
                    match engine::iot_toggle(&mut app.topo, dev_id) {
                        Ok(m) => app.log_line(m),
                        Err(e) => app.log_line(format!("IoT: {e}")),
                    }
                }
            });
        }
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Доступные для регистрации").strong());
    for x in app.topo.devices.values().filter(|x| x.kind.is_iot()).cloned().collect::<Vec<_>>() {
        if x.iot.server == Some(id) {
            continue;
        }
        ui.horizontal(|ui| {
            ui.label(format!("{} ({})", x.name, x.kind.model()));
            if ui.button("Зарегистрировать").clicked() {
                match engine::iot_register(&mut app.topo, x.id, id) {
                    Ok(()) => {
                        app.log_line(format!("{} зарегистрирован", x.name));
                        app.dirty = true;
                    }
                    Err(e) => st.iot_msg = e,
                }
            }
        });
    }
    if !st.iot_msg.is_empty() {
        ui.label(RichText::new(&st.iot_msg).color(theme::err()));
    }
}

fn quick_network_config(
    app: &mut App,
    st: &mut DeviceUi,
    ui: &mut egui::Ui,
    id: DevId,
    d: &Device,
) {
    ui.add_space(8.0);
    ui.label(
        RichText::new("Быстрые настройки")
            .small()
            .strong()
            .color(theme::muted()),
    );
    if d.kind.is_router() {
        ui.label(RichText::new("Интерфейсы").strong());
        egui::Grid::new(("qports", id))
            .num_columns(3)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                ui.label("Порт");
                ui.label("IP-адрес");
                ui.label("Маска");
                ui.end_row();
                for (i, p) in d.ports.iter().enumerate() {
                    ui.label(RichText::new(&p.name).monospace().size(11.0));
                    if let Some(buf) = st.port_ips.get_mut(i) {
                        ui.add(TextEdit::singleline(&mut buf.0).desired_width(130.0));
                        ui.add(TextEdit::singleline(&mut buf.1).desired_width(120.0));
                    }
                    ui.end_row();
                }
            });
        if ui.button("Применить интерфейсы").clicked() {
            let mut updates: Vec<(usize, Option<Ipv4Net>)> = Vec::new();
            for (i, (ip, mask)) in st.port_ips.iter().enumerate() {
                if ip.trim().is_empty() {
                    updates.push((i, None));
                } else if let (Some(addr), Some(prefix)) = (
                    crate::model::parse_ip(ip),
                    mask_to_prefix(mask),
                ) {
                    updates.push((i, Some(Ipv4Net::new(addr, prefix))));
                }
            }
            if let Some(x) = app.topo.device_mut(id) {
                for (i, ip) in updates {
                    if let Some(p) = x.ports.get_mut(i) {
                        p.ip = ip;
                    }
                }
            }
            app.dirty = true;
            st.ip_msg = "Интерфейсы применены".to_string();
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Статические маршруты").strong());
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut st.route_dest).desired_width(120.0).hint_text("сеть/префикс"));
            ui.add(TextEdit::singleline(&mut st.route_mask).desired_width(110.0).hint_text("маска"));
            ui.add(TextEdit::singleline(&mut st.route_via).desired_width(110.0).hint_text("шлюз"));
            if ui.button("Добавить").clicked() {
                let net = if st.route_dest.contains('/') {
                    parse_cidr(&st.route_dest)
                } else {
                    crate::model::parse_ip(&st.route_dest).and_then(|a| {
                        mask_to_prefix(&st.route_mask).map(|p| Ipv4Net::new(a, p))
                    })
                };
                if let (Some(net), Some(via)) = (net, crate::model::parse_ip(&st.route_via)) {
                    if let Some(x) = app.topo.device_mut(id) {
                        x.routes.push(Route::static_route(net, Some(via), None));
                    }
                    app.dirty = true;
                }
            }
        });
        let statics: Vec<(usize, String)> = d
            .routes
            .iter()
            .enumerate()
            .filter(|(_, r)| r.proto == RouteProto::Static)
            .map(|(i, r)| {
                (
                    i,
                    format!(
                        "{} via {}",
                        r.dest.network_str(),
                        r.via.map(|v| v.to_string()).unwrap_or_default()
                    ),
                )
            })
            .collect();
        for (idx, text) in statics {
            ui.horizontal(|ui| {
                ui.label(RichText::new(text).monospace().size(11.0));
                if ui.small_button("×").clicked() {
                    if let Some(x) = app.topo.device_mut(id) {
                        x.routes.remove(idx);
                    }
                    app.dirty = true;
                }
            });
        }
    } else {
        // коммутатор: управление, VLAN и режимы портов
        ui.label(RichText::new("Управление (SVI)").strong());
        ui.horizontal(|ui| {
            ui.label("VLAN");
            ui.add(TextEdit::singleline(&mut st.mgmt_vlan).desired_width(50.0));
            ui.label("IP");
            ui.add(TextEdit::singleline(&mut st.ip_buf).desired_width(120.0));
            ui.label("Маска");
            ui.add(TextEdit::singleline(&mut st.mask_buf).desired_width(110.0));
        });
        ui.horizontal(|ui| {
            ui.label("Шлюз");
            ui.add(TextEdit::singleline(&mut st.gw_buf).desired_width(120.0));
            if ui.button("Применить управление").clicked() {
                let v: u16 = st.mgmt_vlan.trim().parse().unwrap_or(1);
                if let (Some(ip), Some(prefix)) = (
                    crate::model::parse_ip(&st.ip_buf),
                    mask_to_prefix(&st.mask_buf),
                ) {
                    if let Some(x) = app.topo.device_mut(id) {
                        x.ensure_vlan(v).ip = Some(Ipv4Net::new(ip, prefix));
                        x.gateway = crate::model::parse_ip(&st.gw_buf);
                    }
                    app.dirty = true;
                    st.ip_msg = format!("SVI VLAN {v} настроен");
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Новый VLAN");
            ui.add(TextEdit::singleline(&mut st.new_vlan).desired_width(60.0));
            if ui.button("Создать").clicked() {
                if let Ok(v) = st.new_vlan.trim().parse::<u16>() {
                    if let Some(x) = app.topo.device_mut(id) {
                        x.ensure_vlan(v);
                    }
                    app.dirty = true;
                }
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new("Режимы портов").strong());
        let vlan_ids: Vec<u16> = d.vlans.keys().copied().collect();
        let mut changes: Vec<(usize, PortMode)> = Vec::new();
        egui::Grid::new(("qswitch", id))
            .num_columns(2)
            .spacing([8.0, 3.0])
            .show(ui, |ui| {
                for (i, p) in d.ports.iter().enumerate() {
                    ui.label(RichText::new(&p.name).monospace().size(11.0));
                    let cur = match &p.mode {
                        PortMode::Routed => "routed".to_string(),
                        PortMode::Access(v) => format!("VLAN {v}"),
                        PortMode::Trunk { native, .. } => format!("trunk (native {native})"),
                    };
                    let mut chosen: Option<PortMode> = None;
                    egui::ComboBox::from_id_salt(("qmode", id, i))
                        .selected_text(cur)
                        .width(170.0)
                        .show_ui(ui, |ui| {
                            for v in &vlan_ids {
                                let sel = matches!(&p.mode, PortMode::Access(x) if x == v);
                                if ui.selectable_label(sel, format!("VLAN {v}")).clicked() {
                                    chosen = Some(PortMode::Access(*v));
                                    ui.close_menu();
                                }
                            }
                            if ui.selectable_label(p.is_l3(), "routed").clicked() {
                                chosen = Some(PortMode::Routed);
                                ui.close_menu();
                            }
                            if ui.selectable_label(p.mode.is_trunk(), "trunk").clicked() {
                                chosen = Some(PortMode::Trunk {
                                    native: 1,
                                    allowed: vlan_ids.clone(),
                                });
                                ui.close_menu();
                            }
                        });
                    if let Some(m) = chosen {
                        changes.push((i, m));
                    }
                    ui.end_row();
                }
            });
        for (i, m) in changes {
            if let Some(x) = app.topo.device_mut(id) {
                if let Some(p) = x.ports.get_mut(i) {
                    p.mode = m;
                }
            }
            app.dirty = true;
        }
    }
    if !st.ip_msg.is_empty() {
        ui.label(RichText::new(&st.ip_msg).size(12.0).color(theme::muted()));
    }
}

fn cli_tab(app: &mut App, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui.button("Открыть отдельное окно CLI").clicked() {
            app.cli_window = Some(id);
        }
        ui.label(
            RichText::new("При выборе вкладки CLI консоль открывается отдельным окном.")
                .size(12.0)
                .color(theme::muted()),
        );
    });
    ui.separator();
    ui.label(RichText::new("Running-config").strong());
    let mut cfg = d.running_config();
    ui.add(
        TextEdit::multiline(&mut cfg)
            .desired_width(f32::INFINITY)
            .desired_rows(16)
            .code_editor(),
    );
}

fn attributes(app: &App, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id) else { return };
    ui.add_space(4.0);
    egui::Grid::new(("attrs", id)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label("Устройство");
        ui.label(d.kind.title_ru());
        ui.end_row();
        ui.label("Модель");
        ui.label(d.model());
        ui.end_row();
        ui.label("Имя");
        ui.label(&d.name);
        ui.end_row();
        ui.label("Портов");
        ui.label(d.ports.len().to_string());
        ui.end_row();
        ui.label("Вкладки PT");
        ui.label(tabs_for(d.kind).join(", "));
        ui.end_row();
        ui.label("Программа");
        ui.label(if d.program.is_empty() { "не задана" } else { "задана" });
        ui.end_row();
    });
    ui.add_space(8.0);
    ui.label(RichText::new("MAC-адреса").strong());
    for p in &d.ports {
        ui.label(RichText::new(format!("{}  {}", p.name, p.mac)).monospace().size(11.0));
    }
}

fn phone_gui(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    ui.add_space(4.0);
    egui::Frame::new()
        .fill(theme::panel3())
        .corner_radius(8.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("IP Phone").strong().size(14.0));
                ui.label(RichText::new(format!("Номер: {}", d.voip.number)).size(22.0));
                ui.label(format!(
                    "Регистрация: {}",
                    if d.voip.registered { "зарегистрирован" } else { "нет" }
                ));
                ui.label(format!("Протокол: {}  Кодек: {}", d.voip.protocol, d.voip.codec));
                ui.label(format!(
                    "Сервер: {}",
                    d.voip
                        .registrar
                        .map(|x| x.to_string())
                        .unwrap_or_else(|| "—".to_string())
                ));
            });
        });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label("Позвонить:");
        ui.add(TextEdit::singleline(&mut st.phone_target).desired_width(120.0));
        if ui.button("Вызов").clicked() {
            if st.phone_target.trim().is_empty() {
                st.phone_msg = "Введите номер".to_string();
            } else {
                let r = engine::simulate_call(&app.topo, id, st.phone_target.trim());
                st.phone_msg = if r.success {
                    format!("{} ({}, {})", r.message, r.protocol, r.codec)
                } else {
                    r.message
                };
            }
        }
    });
    if !st.phone_msg.is_empty() {
        ui.label(st.phone_msg.clone());
    }
}

fn call_manager(app: &mut App, st: &mut DeviceUi, ui: &mut egui::Ui, id: DevId) {
    let Some(d) = app.topo.device(id).cloned() else { return };
    if d.kind.is_pbx() {
        ui.add_space(4.0);
        ui.label(RichText::new("АТС: абоненты").strong());
        for e in &d.pbx.extensions {
            ui.label(RichText::new(format!("{} → {}", e.0, e.1)).monospace().size(11.0));
        }
        ui.horizontal(|ui| {
            ui.label("Номер:");
            ui.add(TextEdit::singleline(&mut st.pbx_num).desired_width(90.0));
            ui.label("IP:");
            ui.add(TextEdit::singleline(&mut st.pbx_ip).desired_width(140.0));
            if ui.button("Добавить").clicked() {
                if let Some(ip) = crate::model::parse_ip(&st.pbx_ip) {
                    if let Some(x) = app.topo.device_mut(id) {
                        x.pbx.extensions.push((st.pbx_num.clone(), ip));
                    }
                    app.dirty = true;
                }
            }
        });
    } else {
        ui.add_space(4.0);
        ui.label(RichText::new("Call Manager").strong());
        let pbx = app
            .topo
            .devices
            .values()
            .find(|x| x.kind.is_pbx())
            .cloned();
        if let Some(p) = pbx {
            ui.label(format!("АТС: {} ({})", p.name, p.pbx.domain));
            for e in &p.pbx.extensions {
                ui.label(RichText::new(format!("абонент {} → {}", e.0, e.1)).monospace().size(11.0));
            }
        } else {
            ui.label("В топологии нет АТС.");
        }
        ui.label(
            RichText::new("Регистрация телефона: вкладка Config → номер, SIP-сервер, protocol, register.")
                .size(11.0)
                .color(theme::muted()),
        );
    }
}

/// Открыть окно устройства.
pub fn open(app: &mut App, id: DevId) {
    app.dev_window = Some(id);
    app.dev_ui = Some(DeviceUi::new(app, id));
    app.select(Some(id));
}

/// Небольшая сводка для инспектора.
pub fn device_tabs_line(kind: DevKind) -> String {
    tabs_for(kind).join(" · ")
}

pub fn service_badge(dev: &Device) -> String {
    if !engine::is_service_server(dev) {
        return String::new();
    }
    let mut parts: Vec<&str> = Vec::new();
    if dev.server.dhcp.enabled {
        parts.push("DHCP");
    }
    if dev.server.dns.enabled {
        parts.push("DNS");
    }
    if dev.server.http.enabled {
        parts.push("HTTP");
    }
    if dev.server.tftp.enabled {
        parts.push("TFTP");
    }
    if dev.server.email.enabled {
        parts.push("Email");
    }
    if dev.server.ftp.enabled {
        parts.push("FTP");
    }
    if dev.server.ntp.enabled {
        parts.push("NTP");
    }
    if dev.server.aaa.enabled {
        parts.push("AAA");
    }
    if dev.server.iot.enabled {
        parts.push("IoT");
    }
    if parts.is_empty() {
        "сервисы выключены".to_string()
    } else {
        parts.join(" · ")
    }
}
