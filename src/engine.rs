//! Сетевой движок: L2-домены (VLAN), маршрутизация, ACL, туннели,
//! IPsec и симуляция ping/traceroute.

use crate::model::*;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::net::Ipv4Addr;

// ---------------------------------------------------------------------------
// L2-домены (широковещательные сегменты с учётом VLAN)
// ---------------------------------------------------------------------------

type Ep = (DevId, usize);

struct Dsu {
    parent: Vec<usize>,
}

impl Dsu {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }
    fn find(&mut self, x: usize) -> usize {
        if self.parent[x] != x {
            let r = self.find(self.parent[x]);
            self.parent[x] = r;
        }
        self.parent[x]
    }
    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WireTag {
    Untagged(u16),
    Tagged(u16),
}

/// VLAN, которые порт несёт на канальном уровне.
fn port_vlans(mode: &PortMode, global: &[u16]) -> Vec<u16> {
    match mode {
        PortMode::Routed => vec![0],
        PortMode::Access(v) => vec![*v],
        PortMode::Trunk { native, allowed } => {
            let mut v = vec![*native];
            if allowed.is_empty() {
                for g in global {
                    if !v.contains(g) {
                        v.push(*g);
                    }
                }
            } else {
                for a in allowed {
                    if !v.contains(a) {
                        v.push(*a);
                    }
                }
            }
            v
        }
    }
}

fn wire_tags(mode: &PortMode, global: &[u16]) -> Vec<WireTag> {
    match mode {
        PortMode::Routed => vec![WireTag::Untagged(0)],
        PortMode::Access(v) => vec![WireTag::Untagged(*v)],
        PortMode::Trunk { native, allowed } => {
            let mut v = vec![WireTag::Untagged(*native)];
            if allowed.is_empty() {
                for g in global {
                    if g != native {
                        v.push(WireTag::Tagged(*g));
                    }
                }
            } else {
                for a in allowed {
                    if a != native {
                        v.push(WireTag::Tagged(*a));
                    }
                }
            }
            v
        }
    }
}

/// Какие VLAN соединяет конкретная связь (с учётом тегов/нативных VLAN).
fn link_vlans(ma: &PortMode, mb: &PortMode, global: &[u16]) -> Vec<u16> {
    let ta = wire_tags(ma, global);
    let tb = wire_tags(mb, global);
    let mut out: Vec<u16> = Vec::new();
    for a in &ta {
        for b in &tb {
            let v = match (a, b) {
                (WireTag::Untagged(x), WireTag::Untagged(y)) => {
                    if *x == 0 && *y == 0 {
                        Some(0)
                    } else if *x == 0 {
                        Some(*y)
                    } else if *y == 0 {
                        Some(*x)
                    } else if x == y {
                        Some(*x)
                    } else {
                        None
                    }
                }
                (WireTag::Tagged(x), WireTag::Tagged(y)) => {
                    if x == y {
                        Some(*x)
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(v) = v {
                if !out.contains(&v) {
                    out.push(v);
                }
            }
        }
    }
    out
}

fn port_carries_vlan(mode: &PortMode, v: u16) -> bool {
    match mode {
        PortMode::Access(x) => *x == v,
        PortMode::Trunk { native, allowed } => {
            *native == v || allowed.contains(&v) || allowed.is_empty()
        }
        PortMode::Routed => v == 0,
    }
}

/// Ключ узла: порт всегда в разрезе VLAN; routed-порт живёт в VLAN 0.
fn node_key(topo: &Topology, dev: DevId, idx: usize, v: u16) -> Option<(DevId, usize, u16)> {
    let d = topo.device(dev)?;
    let mode = d.eff_mode(idx);
    Some((dev, idx, if mode == PortMode::Routed { 0 } else { v }))
}

/// Карта L2-доменов: домен считается отдельно для каждого VLAN,
/// поэтому trunk не «склеивает» VLAN между собой.
#[derive(Clone, Debug, Default)]
pub struct L2Map {
    root: BTreeMap<(DevId, usize, u16), usize>,
    link_comps: BTreeMap<LinkId, Vec<usize>>,
    port_domains: BTreeMap<(DevId, usize), Vec<usize>>,
}

impl L2Map {
    pub fn build(topo: &Topology) -> Self {
        // Все VLAN, встречающиеся в топологии (для trunk allowed all).
        let mut global_vec: Vec<u16> = vec![1];
        for d in topo.devices.values() {
            for v in d.vlans.keys() {
                if !global_vec.contains(v) {
                    global_vec.push(*v);
                }
            }
            for p in &d.ports {
                match &p.mode {
                    PortMode::Access(v) => {
                        if !global_vec.contains(v) {
                            global_vec.push(*v);
                        }
                    }
                    PortMode::Trunk { native, allowed } => {
                        if !global_vec.contains(native) {
                            global_vec.push(*native);
                        }
                        for a in allowed {
                            if !global_vec.contains(a) {
                                global_vec.push(*a);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        global_vec.sort_unstable();
        global_vec.dedup();

        // VLAN по каждой связи.
        let mut link_vs: BTreeMap<LinkId, Vec<u16>> = BTreeMap::new();
        for l in &topo.links {
            let (Some(da), Some(db)) = (topo.device(l.a.dev), topo.device(l.b.dev)) else {
                continue;
            };
            let (Some(pa), Some(pb)) = (da.ports.get(l.a.port), db.ports.get(l.b.port)) else {
                continue;
            };
            if !pa.enabled || !pb.enabled {
                continue;
            }
            let vs = link_vlans(&da.eff_mode(l.a.port), &db.eff_mode(l.b.port), &global_vec);
            if !vs.is_empty() {
                link_vs.insert(l.id, vs);
            }
        }

        // Узлы (порт, VLAN) + узлы, необходимые для связей.
        let mut keys: Vec<(DevId, usize, u16)> = Vec::new();
        let mut index: BTreeMap<(DevId, usize, u16), usize> = BTreeMap::new();
        for d in topo.devices.values() {
            for (i, p) in d.ports.iter().enumerate() {
                for v in port_vlans(&d.eff_mode(i), &global_vec) {
                    let k = (d.id, i, v);
                    if !index.contains_key(&k) {
                        index.insert(k, keys.len());
                        keys.push(k);
                    }
                }
            }
        }
        for l in &topo.links {
            let Some(vs) = link_vs.get(&l.id) else {
                continue;
            };
            for v in vs {
                for (dev, port) in [(l.a.dev, l.a.port), (l.b.dev, l.b.port)] {
                    if let Some(k) = node_key(topo, dev, port, *v) {
                        if !index.contains_key(&k) {
                            index.insert(k, keys.len());
                            keys.push(k);
                        }
                    }
                }
            }
        }
        if keys.is_empty() {
            return Self::default();
        }
        let mut dsu = Dsu::new(keys.len());

        // Связи: объединяем узлы только в пределах конкретного VLAN.
        for l in &topo.links {
            let Some(vs) = link_vs.get(&l.id) else {
                continue;
            };
            for v in vs {
                let ka = node_key(topo, l.a.dev, l.a.port, *v);
                let kb = node_key(topo, l.b.dev, l.b.port, *v);
                if let (Some(ka), Some(kb)) = (ka, kb) {
                    if let (Some(&ia), Some(&ib)) = (index.get(&ka), index.get(&kb)) {
                        dsu.union(ia, ib);
                    }
                }
            }
        }

        // Внутреннее мостовое соединение портов коммутатора в одном VLAN.
        for d in topo.devices.values() {
            if !d.kind.is_switch()
                && d.kind != DevKind::Wep2ac
                && d.kind != DevKind::Wep3ax
                && d.kind != DevKind::Wep2acSmart
                && d.kind != DevKind::WifiRouter
                && !d.kind.is_iot_gateway()
            {
                continue;
            }
            let mut vlans: Vec<u16> = Vec::new();
            for (pi, _) in d.ports.iter().enumerate() {
                for v in port_vlans(&d.eff_mode(pi), &global_vec) {
                    if v != 0 && !vlans.contains(&v) {
                        vlans.push(v);
                    }
                }
            }
            for v in vlans {
                let ports: Vec<usize> = d
                    .ports
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| p.enabled && d.eff_mode(*i) != PortMode::Routed && port_carries_vlan(&d.eff_mode(*i), v))
                    .map(|(i, _)| i)
                    .collect();
                for w in ports.windows(2) {
                    let ka = (d.id, w[0], v);
                    let kb = (d.id, w[1], v);
                    if let (Some(&a), Some(&b)) = (index.get(&ka), index.get(&kb)) {
                        dsu.union(a, b);
                    }
                }
            }
        }

        // Беспроводные ассоциации: wlan0 клиента или Media Bridge объединяется
        // с wlan0 вышестоящей точки доступа только после аутентификации.
        for client in topo.devices.values() {
            let Some(peer) = wireless_peer(topo, client.id) else {
                continue;
            };
            let vlan_of = |dev_id: DevId, idx: usize| -> Option<u16> {
                let dev = topo.device(dev_id)?;
                let port = dev.ports.get(idx)?;
                Some(match &port.mode {
                    PortMode::Routed => 0,
                    PortMode::Access(v) => *v,
                    PortMode::Trunk { native, .. } => *native,
                })
            };
            if let (Some(vc), Some(va)) = (vlan_of(client.id, peer.client_port), vlan_of(peer.ap, peer.ap_port)) {
                let ka = (client.id, peer.client_port, vc);
                let kb = (peer.ap, peer.ap_port, va);
                if let (Some(&ia), Some(&ib)) = (index.get(&ka), index.get(&kb)) {
                    dsu.union(ia, ib);
                }
            }
        }

        // Стабильные номера доменов.
        let mut root: BTreeMap<(DevId, usize, u16), usize> = BTreeMap::new();
        let mut roots: Vec<usize> = Vec::new();
        for (i, k) in keys.iter().enumerate() {
            let r = dsu.find(i);
            let id = roots.iter().position(|x| *x == r).unwrap_or_else(|| {
                roots.push(r);
                roots.len() - 1
            });
            root.insert(*k, id);
        }

        let mut port_domains: BTreeMap<(DevId, usize), Vec<usize>> = BTreeMap::new();
        for (k, id) in &root {
            let e = port_domains.entry((k.0, k.1)).or_default();
            if !e.contains(id) {
                e.push(*id);
            }
        }

        let mut link_comps: BTreeMap<LinkId, Vec<usize>> = BTreeMap::new();
        for l in &topo.links {
            let Some(vs) = link_vs.get(&l.id) else {
                continue;
            };
            let mut comps: Vec<usize> = Vec::new();
            for v in vs {
                if let Some(ka) = node_key(topo, l.a.dev, l.a.port, *v) {
                    if let Some(&id) = root.get(&ka) {
                        if !comps.contains(&id) {
                            comps.push(id);
                        }
                    }
                }
            }
            link_comps.insert(l.id, comps);
        }

        Self {
            root,
            link_comps,
            port_domains,
        }
    }

    pub fn domain(&self, dev: DevId, port: usize, vlan: u16) -> Option<usize> {
        self.root.get(&(dev, port, vlan)).copied()
    }

    pub fn port_domains(&self, dev: DevId, port: usize) -> &[usize] {
        self.port_domains
            .get(&(dev, port))
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn link_comps(&self, id: LinkId) -> &[usize] {
        self.link_comps.get(&id).map(|v| v.as_slice()).unwrap_or(&[])
    }
}

#[derive(Clone, Debug)]
pub struct WifiPeer {
    pub ap: DevId,
    pub ap_port: usize,
    pub client_port: usize,
    pub signal: u8,
}

pub fn wlan_port_index(dev: &Device) -> Option<usize> {
    dev.ports
        .iter()
        .position(|p| p.media == PortMedia::Wireless)
}

pub fn wireless_signal(a: (f32, f32), b: (f32, f32)) -> u8 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    let dist = (dx * dx + dy * dy).sqrt();
    let s = 100.0 - dist * 100.0 / 550.0;
    s.clamp(0.0, 100.0) as u8
}

fn wireless_auth_ok(client: &Device, ap: &Device) -> bool {
    let cw = &client.wireless;
    let aw = &ap.wireless;
    if aw.mode == "client-bridge" {
        return false; // вышестоящая точка сама является бриджем
    }
    if !cw.enabled || !aw.enabled || cw.ssid.trim().is_empty() {
        return false;
    }
    if cw.ssid.trim() != aw.ssid.trim() {
        return false;
    }
    let asec = aw.security.to_lowercase();
    if asec == "open" {
        return true;
    }
    cw.security.to_lowercase() == asec && cw.password == aw.password && !aw.password.is_empty()
}

/// Точка доступа, с которой клиент сейчас ассоциирован (если аутентификация пройдена).
pub fn wireless_peer(topo: &Topology, client_id: DevId) -> Option<WifiPeer> {
    let client = topo.device(client_id)?;
    if !client.kind.is_wireless_client()
        && !(client.kind.is_ap() && client.wireless.mode == "client-bridge")
    {
        return None;
    }
    let cport = wlan_port_index(client)?;
    if !client.ports.get(cport).map(|p| p.enabled).unwrap_or(false) {
        return None;
    }
    let mut best: Option<WifiPeer> = None;
    for ap in topo.devices.values() {
        if !ap.kind.is_ap() || ap.id == client_id {
            continue;
        }
        let Some(aport) = wlan_port_index(ap) else { continue };
        if !ap.ports.get(aport).map(|p| p.enabled).unwrap_or(false) {
            continue;
        }
        if !wireless_auth_ok(client, ap) {
            continue;
        }
        let signal = wireless_signal(client.pos, ap.pos);
        if signal < 20 && !topo.sim_wireless_unlimited {
            continue;
        }
        let peer = WifiPeer {
            ap: ap.id,
            ap_port: aport,
            client_port: cport,
            signal,
        };
        if best.as_ref().map(|b| peer.signal > b.signal).unwrap_or(true) {
            best = Some(peer);
        }
    }
    best
}

/// Человекочитаемая причина, почему беспроводное подключение не установлено.
pub fn wireless_block_reason(topo: &Topology, client_id: DevId) -> Option<String> {
    let client = topo.device(client_id)?;
    if !client.kind.is_wireless_client()
        && !(client.kind.is_ap() && client.wireless.mode == "client-bridge")
    {
        return None;
    }
    let cw = &client.wireless;
    if !cw.enabled {
        return Some("Беспроводной адаптер выключен".to_string());
    }
    if cw.ssid.trim().is_empty() {
        return Some("Не задана целевая SSID".to_string());
    }
    let mut ssid_seen = false;
    let mut nearest: Option<i32> = None;
    for ap in topo.devices.values() {
        if !ap.kind.is_ap() {
            continue;
        }
        let aw = &ap.wireless;
        if aw.ssid.trim() != cw.ssid.trim() {
            continue;
        }
        ssid_seen = true;
        let sig = wireless_signal(client.pos, ap.pos) as i32;
        nearest = Some(match nearest {
            Some(n) => n.max(sig),
            None => sig,
        });
        if wireless_auth_ok(client, ap) {
            if sig >= 20 || topo.sim_wireless_unlimited {
                return None;
            }
            return Some(format!(
                "Слишком слабый сигнал ({sig}%). Придвиньте устройство ближе к точке доступа"
            ));
        }
    }
    if !ssid_seen {
        return Some(format!("Сеть «{}» не найдена", cw.ssid.trim()));
    }
    let _ = nearest;
    Some("Неверный пароль или несовпадающий режим безопасности (WPA2/WPA3)".to_string())
}

pub fn wireless_clients_of(topo: &Topology, ap_id: DevId) -> Vec<DevId> {
    topo.devices
        .values()
        .filter(|d| wireless_peer(topo, d.id).map(|p| p.ap == ap_id).unwrap_or(false))
        .map(|d| d.id)
        .collect()
}

/// Домен интерфейса: физический порт, SVI или туннель.
pub fn iface_domain(topo: &Topology, l2: &L2Map, dev: DevId, iface: &str) -> Option<usize> {
    let d = topo.device(dev)?;
    let n = normalize_ifname(iface);
    if let Some(rest) = n.strip_prefix("vlan") {
        let v: u16 = rest.parse().ok()?;
        let (idx, _) = d
            .ports
            .iter()
            .enumerate()
            .find(|(_, p)| p.enabled && p.mode != PortMode::Routed && p.carries(Some(v)))?;
        return l2.domain(dev, idx, v);
    }
    if n.starts_with("tunnel") {
        // У туннеля собственный виртуальный домен: связность проверяется
        // отдельно по паре source/destination.
        return Some(1_000_000 + dev as usize);
    }
    let idx = d.port_index(&n)?;
    let p = d.ports.get(idx)?;
    match &p.mode {
        PortMode::Routed => l2.domain(dev, idx, 0),
        PortMode::Access(v) => l2.domain(dev, idx, *v),
        PortMode::Trunk { native, .. } => l2.domain(dev, idx, *native),
    }
}

/// BFS по устройствам внутри одного L2-домена (через коммутаторы).
pub fn l2_path(topo: &Topology, l2: &L2Map, from: DevId, to: DevId) -> Option<Vec<DevId>> {
    if from == to {
        return Some(vec![from]);
    }
    let dev_from = topo.device(from)?;
    let mut start_domains: Vec<usize> = Vec::new();
    for (i, _) in dev_from.ports.iter().enumerate() {
        for d in l2.port_domains(from, i) {
            if !start_domains.contains(d) {
                start_domains.push(*d);
            }
        }
    }
    if start_domains.is_empty() {
        return None;
    }
    let mut queue: VecDeque<(DevId, usize, Vec<DevId>)> = VecDeque::new();
    let mut seen: HashSet<(DevId, usize)> = HashSet::new();
    for d in start_domains {
        queue.push_back((from, d, vec![from]));
        seen.insert((from, d));
    }
    while let Some((cur, dom, path)) = queue.pop_front() {
        if cur == to && path.len() > 1 {
            return Some(path);
        }
        for l in topo.links.iter().filter(|l| l.touches(cur)) {
            if !l2.link_comps(l.id).contains(&dom) {
                continue;
            }
            let remote = if l.a.dev == cur {
                Endpoint {
                    dev: l.b.dev,
                    port: l.b.port,
                }
            } else {
                Endpoint {
                    dev: l.a.dev,
                    port: l.a.port,
                }
            };
            if !l2.port_domains(remote.dev, remote.port).contains(&dom) {
                continue;
            }
            let key = (remote.dev, dom);
            if seen.insert(key) {
                let mut p = path.clone();
                if !p.contains(&remote.dev) {
                    p.push(remote.dev);
                }
                queue.push_back((remote.dev, dom, p));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Маршрутизация: статика + динамические OSPF-маршруты
// ---------------------------------------------------------------------------

/// Маршруты, вычисленные протоколом OSPF (по топологии и включённым
/// на интерфейсах area).
pub fn ospf_routes(topo: &Topology, dev: DevId) -> Vec<Route> {
    let Some(d) = topo.device(dev) else {
        return Vec::new();
    };
    if !d.ospf.enabled {
        return Vec::new();
    }
    let mut best: BTreeMap<(Ipv4Addr, u8), Route> = BTreeMap::new();
    let mut seen: HashSet<DevId> = HashSet::new();
    seen.insert(dev);
    let mut queue: VecDeque<(DevId, Ipv4Addr, u32)> = VecDeque::new();

    for l in topo.links.iter().filter(|l| l.touches(dev)) {
        let (lp, rid, rp) = if l.a.dev == dev {
            (l.a.port, l.b.dev, l.b.port)
        } else {
            (l.b.port, l.a.dev, l.a.port)
        };
        let pa = &d.ports[lp];
        let Some(r) = topo.device(rid) else { continue };
        let pb = &r.ports[rp];
        if pa.ospf_area.is_none() || pb.ospf_area.is_none() || pa.ospf_area != pb.ospf_area {
            continue;
        }
        if !r.ospf.enabled {
            continue;
        }
        let Some(n) = pb.ip else { continue };
        seen.insert(rid);
        queue.push_back((rid, n.addr, 1));
    }

    while let Some((cur, first_hop, metric)) = queue.pop_front() {
        let Some(cd) = topo.device(cur) else { continue };
        let mut nets: Vec<Ipv4Net> = cd.connected_nets().iter().map(|(n, _)| *n).collect();
        for (n, _) in &cd.ospf.networks {
            nets.push(*n);
        }
        for net in nets {
            if d.local_route(net.addr).is_some() {
                continue;
            }
            let key = (net.network(), net.prefix);
            let iface = d.local_route(first_hop).map(|(_, i)| i);
            let route = Route {
                dest: Ipv4Net {
                    addr: net.network(),
                    prefix: net.prefix,
                },
                via: if first_hop.is_unspecified() {
                    None
                } else {
                    Some(first_hop)
                },
                iface,
                metric,
                proto: RouteProto::Ospf,
                admin: 110,
            };
            match best.get(&key) {
                Some(old) if old.metric <= metric => {}
                _ => {
                    best.insert(key, route);
                }
            }
        }
        for l in topo.links.iter().filter(|l| l.touches(cur)) {
            let (lp, nid, rp) = if l.a.dev == cur {
                (l.a.port, l.b.dev, l.b.port)
            } else {
                (l.b.port, l.a.dev, l.a.port)
            };
            let Some(nd) = topo.device(nid) else { continue };
            if cd.ports[lp].ospf_area.is_none() || nd.ports[rp].ospf_area.is_none() {
                continue;
            }
            if !nd.ospf.enabled || !nd.ports[rp].enabled {
                continue;
            }
            if seen.insert(nid) {
                queue.push_back((nid, first_hop, metric + 1));
            }
        }
    }

    best.into_values().collect()
}

/// Маршруты RIPv2: сети, анонсируемые RIP-маршрутизаторами.
pub fn rip_routes(topo: &Topology, dev: DevId) -> Vec<Route> {
    let Some(d) = topo.device(dev) else {
        return Vec::new();
    };
    if !d.rip.enabled {
        return Vec::new();
    }
    let advertised = |r: &Device| -> Vec<Ipv4Net> {
        let mut nets: Vec<Ipv4Net> = r
            .connected_nets()
            .iter()
            .map(|(n, _)| Ipv4Net {
                addr: n.network(),
                prefix: n.prefix,
            })
            .collect();
        if !r.rip.networks.is_empty() {
            nets.retain(|n| {
                r.rip
                    .networks
                    .iter()
                    .any(|rn| rn.contains(n.addr) || rn.network() == n.network())
            });
        }
        nets
    };

    let mut best: BTreeMap<(Ipv4Addr, u8), Route> = BTreeMap::new();
    let mut seen: HashSet<DevId> = HashSet::new();
    seen.insert(dev);
    let mut queue: VecDeque<(DevId, Ipv4Addr, u32)> = VecDeque::new();

    for l in topo.links.iter().filter(|l| l.touches(dev)) {
        let (lp, rid, rp) = if l.a.dev == dev {
            (l.a.port, l.b.dev, l.b.port)
        } else {
            (l.b.port, l.a.dev, l.a.port)
        };
        let Some(pb) = topo.device(rid) else { continue };
        if !pb.rip.enabled {
            continue;
        }
        let (Some(pip), Some(nip)) = (d.ports[lp].ip, pb.ports[rp].ip) else {
            continue;
        };
        if !d.rip.networks.is_empty()
            && !d.rip.networks.iter().any(|n| n.contains(pip.addr))
        {
            continue;
        }
        seen.insert(rid);
        queue.push_back((rid, nip.addr, 1));
    }

    while let Some((cur, first_hop, metric)) = queue.pop_front() {
        if metric > 15 {
            continue;
        }
        let Some(cd) = topo.device(cur) else { continue };
        for net in advertised(cd) {
            if d.local_route(net.addr).is_some() {
                continue;
            }
            let key = (net.network(), net.prefix);
            let route = Route {
                dest: Ipv4Net {
                    addr: net.network(),
                    prefix: net.prefix,
                },
                via: Some(first_hop),
                iface: d.local_route(first_hop).map(|(_, i)| i),
                metric,
                proto: RouteProto::Rip,
                admin: 120,
            };
            match best.get(&key) {
                Some(old) if old.metric <= metric => {}
                _ => {
                    best.insert(key, route);
                }
            }
        }
        for l in topo.links.iter().filter(|l| l.touches(cur)) {
            let (lp, nid, rp) = if l.a.dev == cur {
                (l.a.port, l.b.dev, l.b.port)
            } else {
                (l.b.port, l.a.dev, l.a.port)
            };
            let Some(nd) = topo.device(nid) else { continue };
            if !nd.rip.enabled || !cd.ports[lp].enabled || !nd.ports[rp].enabled {
                continue;
            }
            if seen.insert(nid) {
                queue.push_back((nid, first_hop, metric + 1));
            }
        }
    }

    best.into_values().collect()
}

/// Полный поиск маршрута: подключённые сети, статика, OSPF, RIP.
pub fn route_lookup(topo: &Topology, dev: DevId, dst: Ipv4Addr) -> Option<Route> {
    let d = topo.device(dev)?;
    let mut candidates: Vec<Route> = Vec::new();
    if let Some(r) = d.route_lookup(dst) {
        candidates.push(r);
    }
    // ПК/сервер: шлюз по умолчанию.
    if d.kind.is_end_device() {
        if let Some(gw) = d.gateway {
            candidates.push(Route {
                dest: Ipv4Net::new(Ipv4Addr::UNSPECIFIED, 0),
                via: Some(gw),
                iface: d.ports.first().map(|p| p.name.clone()),
                metric: 10,
                proto: RouteProto::Static,
                admin: 1,
            });
        }
    }
    for r in ospf_routes(topo, dev) {
        if r.dest.contains(dst) {
            candidates.push(r);
        }
    }
    for r in rip_routes(topo, dev) {
        if r.dest.contains(dst) {
            candidates.push(r);
        }
    }
    candidates.sort_by(|a, b| {
        b.dest
            .prefix
            .cmp(&a.dest.prefix)
            .then(a.admin.cmp(&b.admin))
    });
    candidates.into_iter().next()
}

// ---------------------------------------------------------------------------
// IP-телефония: регистрация и звонки
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct CallResult {
    pub success: bool,
    pub message: String,
    pub path: Vec<DevId>,
    pub protocol: String,
    pub codec: String,
    pub target: Option<DevId>,
}

fn phone_ip(d: &Device) -> Option<Ipv4Addr> {
    d.ports.iter().find_map(|p| p.ip.map(|n| n.addr))
}

fn pbx_ip(d: &Device) -> Option<Ipv4Addr> {
    d.connected_nets().first().map(|(n, _)| n.addr)
}

/// Звонок с IP-телефона на внутренний номер через АТС (SIP/SCCP).
pub fn simulate_call(topo: &Topology, src: DevId, number: &str) -> CallResult {
    let mut res = CallResult::default();
    let Some(phone) = topo.device(src) else {
        res.message = "Источник не найден".to_string();
        return res;
    };
    if !phone.kind.is_phone() {
        res.message = format!("{}: звонки доступны только с IP-телефона", phone.name);
        return res;
    }
    res.protocol = phone.voip.protocol.clone();
    res.codec = phone.voip.codec.clone();
    let Some(registrar) = phone.voip.registrar else {
        res.message = format!("{}: не задан SIP-сервер (АТС)", phone.name);
        return res;
    };
    if phone.voip.number.is_empty() {
        res.message = format!("{}: не задан внутренний номер", phone.name);
        return res;
    }
    let Some(pbx) = topo
        .devices
        .values()
        .find(|d| d.kind.is_pbx() && pbx_ip(d) == Some(registrar))
    else {
        res.message = format!("{}: АТС {registrar} не найдена", phone.name);
        return res;
    };
    if number == phone.voip.number {
        res.message = "Занято: вызов собственного номера".to_string();
        return res;
    }
    // Абонент: телефон, зарегистрированный на этой АТС, либо статическое
    // расширение в таблице АТС.
    let mut target_dev: Option<DevId> = None;
    let mut target_ip: Option<Ipv4Addr> = None;
    for d in topo.devices.values().filter(|d| d.kind.is_phone()) {
        if d.voip.number == number && d.voip.registrar == Some(registrar) {
            target_dev = Some(d.id);
            target_ip = phone_ip(d);
            break;
        }
    }
    if target_dev.is_none() {
        if let Some((_, ip)) = pbx.pbx.extensions.iter().find(|(n, _)| n == number) {
            target_ip = Some(*ip);
            target_dev = device_by_ip(topo, *ip);
        }
    }
    let Some(target_dev) = target_dev else {
        res.message = format!("Абонент {number} не зарегистрирован на АТС");
        return res;
    };
    let Some(target) = topo.device(target_dev) else {
        res.message = format!("Абонент {number} недоступен");
        return res;
    };
    if target.voip.protocol != phone.voip.protocol {
        res.message = format!(
            "Нет совместимости протоколов: {} ↔ {} (нужен транскодер)",
            phone.voip.protocol.to_uppercase(),
            target.voip.protocol.to_uppercase()
        );
        return res;
    }
    let _ = target_ip;
    let l2 = L2Map::build(topo);
    let to_pbx = l2_path(topo, &l2, src, pbx.id);
    let from_pbx = l2_path(topo, &l2, pbx.id, target_dev);
    let (Some(p1), Some(p2)) = (to_pbx, from_pbx) else {
        res.message = format!("Нет L2-связи между {} и АТС", phone.name);
        return res;
    };
    res.path = p1.clone();
    for id in p2.iter().skip(1) {
        res.path.push(*id);
    }
    res.success = true;
    res.target = Some(target_dev);
    res.message = format!(
        "Звонок {} → {number} установлен: {}, {}, RTP-поток 20 мс",
        phone.voip.number,
        phone.voip.protocol.to_uppercase(),
        phone.voip.codec.to_uppercase()
    );
    res
}

/// Таблица абонентов АТС: номер, IP, имя устройства.
pub fn phone_directory(topo: &Topology, pbx_addr: Ipv4Addr) -> Vec<(String, Ipv4Addr, String)> {
    let mut out = Vec::new();
    for d in topo.devices.values().filter(|d| d.kind.is_phone()) {
        if d.voip.registrar == Some(pbx_addr) && !d.voip.number.is_empty() {
            if let Some(ip) = phone_ip(d) {
                out.push((d.voip.number.clone(), ip, d.name.clone()));
            }
        }
    }
    if let Some(pbx) = topo
        .devices
        .values()
        .find(|d| d.kind.is_pbx() && pbx_ip(d) == Some(pbx_addr))
    {
        for (num, ip) in &pbx.pbx.extensions {
            if !out.iter().any(|(n, _, _)| n == num) {
                let name = device_by_ip(topo, *ip)
                    .and_then(|id| topo.device(id))
                    .map(|d| d.name.clone())
                    .unwrap_or_else(|| "статический".to_string());
                out.push((num.clone(), *ip, name));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

// ---------------------------------------------------------------------------
// Ping / traceroute
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct HopInfo {
    pub dev: DevId,
    pub name: String,
    pub ip: Option<Ipv4Addr>,
    pub note: String,
}

#[derive(Clone, Debug, Default)]
pub struct PingResult {
    pub success: bool,
    pub source: Option<Ipv4Addr>,
    pub target: Option<Ipv4Addr>,
    pub path: Vec<DevId>,
    pub hops: Vec<HopInfo>,
    pub message: String,
    pub rtt_ms: u32,
    pub encrypted: bool,
    pub tunnel: bool,
    pub nat: Vec<String>,
    /// Индекс в path устройства, на котором пакет отброшен (None при успехе).
    pub fail_hop: Option<usize>,
    pub fail_reason: String,
}

impl PingResult {
    fn fail(msg: impl Into<String>) -> Self {
        Self {
            success: false,
            message: msg.into(),
            ..Default::default()
        }
    }
}

fn owner_of_ip(topo: &Topology, ip: Ipv4Addr) -> Option<(DevId, String)> {
    for d in topo.devices.values() {
        for (iface, net) in d.l3_ifaces() {
            if net.addr == ip {
                return Some((d.id, iface));
            }
        }
    }
    // ПК/серверы без явного L3-интерфейса в списке тоже имеют IP.
    None
}

fn find_acl_deny(
    topo: &Topology,
    dev: DevId,
    iface: &str,
    dir_in: bool,
    src: Ipv4Addr,
    dst: Ipv4Addr,
    proto: &str,
) -> Option<String> {
    let d = topo.device(dev)?;
    let idx = d.port_index(iface)?;
    let p = &d.ports[idx];
    let name = if dir_in { p.acl_in.as_ref() } else { p.acl_out.as_ref() }?;
    let acl = d.acl(name)?;
    if acl.permits(proto, src, dst, None) {
        None
    } else {
        Some(format!(
            "ACL {} отклонил {} {} -> {} ({})",
            acl.name, proto, src, dst, if dir_in { "in" } else { "out" }
        ))
    }
}

/// Проверка необходимости/наличия IPsec для трафика, уходящего с интерфейса.
fn ipsec_check(
    topo: &Topology,
    dev: DevId,
    iface: &str,
    src: Ipv4Addr,
    dst: Ipv4Addr,
) -> Result<bool, String> {
    let d = match topo.device(dev) {
        Some(d) => d,
        None => return Ok(false),
    };
    let idx = match d.port_index(iface) {
        Some(i) => i,
        None => {
            // Туннельный интерфейс: crypto map может стоять на физическом
            // порту — источнике туннеля (IPsec поверх GRE).
            let tid = iface
                .strip_prefix("tunnel")
                .and_then(|s| s.trim().parse::<u16>().ok());
            let src_ip = tid
                .and_then(|id| d.tunnels.iter().find(|x| x.id == id))
                .and_then(|x| x.source);
            match src_ip
                .and_then(|sip| {
                    d.ports
                        .iter()
                        .position(|p| p.ip.map(|n| n.addr) == Some(sip) && p.crypto_map.is_some())
                })
                .or_else(|| d.ports.iter().position(|p| p.crypto_map.is_some()))
            {
                Some(i) => i,
                None => return Ok(false),
            }
        }
    };
    let p = &d.ports[idx];
    let map_name = match &p.crypto_map {
        Some(m) => m.clone(),
        None => return Ok(false),
    };
    let maps: Vec<&CryptoMap> = d
        .ipsec
        .maps
        .iter()
        .filter(|m| m.name.eq_ignore_ascii_case(&map_name) && m.enabled)
        .collect();
    if maps.is_empty() {
        return Err(format!(
            "IPsec: crypto map {} не сконфигурирована на {}",
            map_name, d.name
        ));
    }
    for m in maps {
        let matches = match &m.acl {
            Some(name) => d
                .acl(name)
                .map(|a| a.permits("ip", src, dst, None))
                .unwrap_or(true),
            None => true,
        };
        if !matches {
            continue;
        }
        // Ищем парную конфигурацию у пира.
        let peer_ok = owner_of_ip(topo, m.peer)
            .and_then(|(pid, _)| topo.device(pid))
            .map(|peer| {
                peer.ipsec
                    .maps
                    .iter()
                    .any(|pm| pm.enabled && pm.psk == m.psk)
            })
            .unwrap_or(false);
        if !peer_ok {
            return Err(format!(
                "IPsec: фаза 2 не поднята (нет SA с пиром {})",
                m.peer
            ));
        }
        return Ok(true);
    }
    Ok(false)
}

fn tunnel_up(topo: &Topology, _dev: DevId, tunnel: &Tunnel) -> Result<DevId, String> {
    let (Some(src_ip), Some(dst_ip)) = (tunnel.source, tunnel.dest) else {
        return Err(format!("tunnel{}: не заданы source/destination", tunnel.id));
    };
    let (remote_id, _) = owner_of_ip(topo, dst_ip)
        .ok_or_else(|| format!("tunnel{}: адрес {} недостижим", tunnel.id, dst_ip))?;
    let remote = topo
        .device(remote_id)
        .ok_or_else(|| "tunnel: удалённое устройство не найдено".to_string())?;
    let back = remote
        .tunnels
        .iter()
        .find(|t| t.enabled && t.dest == Some(src_ip) && t.source == Some(dst_ip));
    if back.is_none() {
        return Err(format!(
            "tunnel{}: ответный туннель на {} не настроен",
            tunnel.id, remote.name
        ));
    }
    Ok(remote_id)
}

/// Симуляция ping. `src_iface` — предпочтительный интерфейс источника.
fn nat_inside_net(dev: &Device) -> Option<Ipv4Net> {
    if dev.nat.inside.is_empty() {
        return None;
    }
    dev.iface_ip(&dev.nat.inside)
}

fn nat_same_iface(a: &str, b: &str) -> bool {
    !a.is_empty() && normalize_ifname(a) == normalize_ifname(b)
}

/// PAT: если пакет идёт с inside на outside, возвращает (внешний IP, описание).
fn nat_translate(dev: &Device, flow_src: Ipv4Addr, dst: Ipv4Addr, egress: &str) -> Option<(Ipv4Addr, String)> {
    if !dev.nat.enabled || !nat_same_iface(egress, &dev.nat.outside) {
        return None;
    }
    let inside_net = nat_inside_net(dev)?;
    if !inside_net.contains(flow_src) {
        return None;
    }
    let outside_ip = dev.iface_ip(&dev.nat.outside)?.addr;
    let h = u32::from(flow_src) ^ u32::from(dst).rotate_left(7) ^ 0x9e37_79b9;
    let port = 40000 + (h % 20000) as u16;
    Some((
        outside_ip,
        format!(
            "NAT PAT {}:{} -> {}:{} ({} -> {})",
            flow_src, port, outside_ip, port, dev.nat.inside, dev.nat.outside
        ),
    ))
}

/// Входящий пакет снаружи без активной сессии PAT отбрасывается.
fn nat_inbound_drop(dev: &Device, flow_src: Ipv4Addr, dst: Ipv4Addr, egress: &str) -> bool {
    if !dev.nat.enabled || !nat_same_iface(egress, &dev.nat.inside) {
        return false;
    }
    match nat_inside_net(dev) {
        Some(net) => net.contains(dst) && !net.contains(flow_src),
        None => false,
    }
}

/// BFS-обход по физическим связям и беспроводным ассоциациям (L2-соседство).
fn l2_walk(topo: &Topology, from: DevId, to: DevId) -> Vec<DevId> {
    if from == to {
        return vec![from];
    }
    let mut prev: std::collections::HashMap<DevId, DevId> = std::collections::HashMap::new();
    let mut queue: std::collections::VecDeque<DevId> = std::collections::VecDeque::new();
    queue.push_back(from);
    prev.insert(from, from);
    let neighbors = |id: DevId, topo: &Topology| -> Vec<DevId> {
        let mut out: Vec<DevId> = Vec::new();
        for l in &topo.links {
            if l.a.dev == id && !out.contains(&l.b.dev) {
                out.push(l.b.dev);
            }
            if l.b.dev == id && !out.contains(&l.a.dev) {
                out.push(l.a.dev);
            }
        }
        if let Some(peer) = wireless_peer(topo, id) {
            if !out.contains(&peer.ap) {
                out.push(peer.ap);
            }
        }
        for d in topo.devices.values() {
            if wireless_peer(topo, d.id).map(|p| p.ap) == Some(id) && !out.contains(&d.id) {
                out.push(d.id);
            }
        }
        out
    };
    while let Some(cur) = queue.pop_front() {
        for nb in neighbors(cur, topo) {
            if !prev.contains_key(&nb) {
                prev.insert(nb, cur);
                if nb == to {
                    let mut path = vec![to];
                    let mut x = to;
                    while x != from {
                        x = prev[&x];
                        path.push(x);
                    }
                    path.reverse();
                    return path;
                }
                queue.push_back(nb);
            }
        }
    }
    vec![from]
}

/// Путь пакета для анимации и Event List: L3-путь PingResult разворачивается
/// в последовательность всех промежуточных L2-устройств (коммутаторы, AP, мост),
/// как это показывает Packet Tracer в режиме симуляции. Для ping внутри одной
/// подсети L3-путь состоит только из отправителя — без этого конверту негде идти.
pub fn display_path(topo: &Topology, res: &PingResult, dst_ip: Ipv4Addr) -> Vec<DevId> {
    let mut seq = res.path.clone();
    if seq.is_empty() {
        return seq;
    }
    if res.success {
        if let Some((oid, _)) = owner_of_ip(topo, dst_ip) {
            if seq.last() != Some(&oid) {
                seq.push(oid);
            }
        }
    }
    let mut out: Vec<DevId> = Vec::new();
    for w in seq.windows(2) {
        let walk = l2_walk(topo, w[0], w[1]);
        if out.is_empty() {
            out.extend(walk);
        } else {
            out.extend(walk.into_iter().skip(1));
        }
    }
    if out.is_empty() {
        out = seq;
    }
    out
}

pub fn simulate_ping(
    topo: &Topology,
    src: DevId,
    dst: Ipv4Addr,
    source_iface: Option<&str>,
) -> PingResult {
    let mut r = simulate_ping_inner(topo, src, dst, source_iface);
    if !r.success {
        r.fail_reason = r.message.clone();
        r.fail_hop = Some(r.path.len().saturating_sub(1));
    }
    r
}

fn simulate_ping_inner(
    topo: &Topology,
    src_dev: DevId,
    dst_ip: Ipv4Addr,
    src_iface: Option<&str>,
) -> PingResult {
    let l2 = L2Map::build(topo);
    let Some(src) = topo.device(src_dev) else {
        return PingResult::fail("Источник не найден");
    };

    // Выбор исходящего интерфейса и адреса источника.
    let (sip, _siface) = match src_iface.and_then(|i| src.iface_ip(i).map(|n| (i.to_string(), n))) {
        Some((i, n)) => (n.addr, i),
        None => {
            if src.kind.is_end_device() {
                match src.ports.iter().find_map(|p| p.ip.map(|n| (p.name.clone(), n))) {
                    Some((i, n)) => (n.addr, i),
                    None => return PingResult::fail(format!("{}: IP-адрес не задан", src.name)),
                }
            } else {
                // Выбираем интерфейс, чья сеть содержит адрес назначения, иначе первый с IP.
                let mut pick: Option<(String, Ipv4Net)> = None;
                for (iface, net) in src.l3_ifaces() {
                    if net.contains(dst_ip) {
                        pick = Some((iface, net));
                        break;
                    }
                }
                if pick.is_none() {
                    pick = src.l3_ifaces().into_iter().next();
                }
                match pick {
                    Some((i, n)) => (n.addr, i),
                    None => return PingResult::fail(format!("{}: нет IP на интерфейсах", src.name)),
                }
            }
        }
    };

    let mut result = PingResult {
        success: false,
        source: Some(sip),
        target: Some(dst_ip),
        path: vec![src_dev],
        hops: Vec::new(),
        message: String::new(),
        rtt_ms: 1,
        encrypted: false,
        tunnel: false,
        nat: Vec::new(),
        fail_hop: None,
        fail_reason: String::new(),
    };

    let mut flow_src = sip;

    if src.kind.is_end_device() && src.gateway.is_none() {
        let local = src.local_route(dst_ip).is_some();
        if !local {
            result.message = format!("{}: шлюз по умолчанию не задан", src.name);
            return result;
        }
    }

    // Пакет локально на устройстве?
    if src.iface_ip("lo").map(|n| n.addr) == Some(dst_ip) || dst_ip == sip {
        result.success = true;
        result.message = format!(
            "Ответ от {}: число байт=32 время<1 мс TTL=128",
            dst_ip
        );
        result.hops.push(HopInfo {
            dev: src_dev,
            name: src.name.clone(),
            ip: Some(sip),
            note: "источник".to_string(),
        });
        return result;
    }

    let mut current = src_dev;
    let mut visited = HashSet::new();
    let mut guard = 0;

    loop {
        guard += 1;
        if guard > 32 {
            result.message = "Превышено число переходов (TTL exceeded)".to_string();
            return result;
        }
        if !visited.insert(current) {
            result.message = format!(
                "Маршрутная петля на {}",
                topo.device(current).map(|d| d.name.as_str()).unwrap_or("?")
            );
            return result;
        }
        let dev = match topo.device(current) {
            Some(d) => d,
            None => {
                result.message = "Устройство не найдено".to_string();
                return result;
            }
        };
        if let Some((_, iface)) = dev
            .l3_ifaces()
            .into_iter()
            .find(|(_, n)| n.addr == dst_ip)
        {
            // Адрес принадлежит этому устройству.
            result.success = true;
            result.hops.push(HopInfo {
                dev: dev.id,
                name: dev.name.clone(),
                ip: Some(dst_ip),
                note: format!("получатель ({iface})"),
            });
            result.message = format!(
                "Ответ от {}: число байт=32 время={} мс TTL={}",
                dst_ip,
                result.rtt_ms,
                128 - result.hops.len() as u32
            );
            return result;
        }

        let route = match route_lookup(topo, current, dst_ip) {
            Some(r) => r,
            None => {
                result.message = format!("{}: сеть {} недоступна", dev.name, dst_ip);
                return result;
            }
        };

        if route.proto == RouteProto::Connected {
            // Доставка внутри подключённой сети.
            let iface = route.iface.clone().unwrap_or_default();
            let mut iter_nat_note = String::new();
            if nat_inbound_drop(dev, flow_src, dst_ip, &iface) {
                result.message = format!(
                    "NAT ({}): входящий пакет {} -> {} отброшен — нет активной сессии трансляции",
                    dev.name, flow_src, dst_ip
                );
                return result;
            }
            if let Some((outside_ip, desc)) = nat_translate(dev, flow_src, dst_ip, &iface) {
                if !result.nat.contains(&desc) {
                    result.nat.push(desc.clone());
                }
                iter_nat_note = desc;
                flow_src = outside_ip;
            }
            if let Some(deny) =
                find_acl_deny(topo, dev.id, &iface, false, flow_src, dst_ip, "icmp")
            {
                result.message = deny;
                return result;
            }
            let owner = owner_of_ip(topo, dst_ip);
            let Some((oid, oiface)) = owner else {
                result.message = format!("{}: нет ARP-ответа от {}", dev.name, dst_ip);
                return result;
            };
            let dom_a = iface_domain(topo, &l2, dev.id, &iface);
            let dom_b = iface_domain(topo, &l2, oid, &oiface);
            let same = match (dom_a, dom_b) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            };
            if !same {
                result.message = format!(
                    "{}: {} находится в другом VLAN/сегменте",
                    dev.name, dst_ip
                );
                return result;
            }
            if let Some(od) = topo.device(oid) {
                if let Some(deny) =
                    find_acl_deny(topo, oid, &oiface, true, flow_src, dst_ip, "icmp")
                {
                    result.message = deny;
                    return result;
                }
                if let Some(path) = l2_path(topo, &l2, current, oid) {
                    for id in path.iter().skip(1) {
                        result.path.push(*id);
                    }
                }
                result.success = true;
                result.hops.push(HopInfo {
                    dev: od.id,
                    name: od.name.clone(),
                    ip: Some(dst_ip),
                    note: if iter_nat_note.is_empty() { format!("получатель ({oiface})") } else { format!("получатель ({oiface}) · {iter_nat_note}") },
                });
                result.rtt_ms += 1;
                result.message = format!(
                    "Ответ от {}: число байт=32 время={} мс TTL={}",
                    dst_ip,
                    result.rtt_ms,
                    128 - result.hops.len() as u32
                );
                return result;
            }
            result.message = format!("{}: адрес {} не найден", dev.name, dst_ip);
            return result;
        }

        // Туннель?
        if let Some(iface) = &route.iface {
            if let Some(rest) = normalize_ifname(iface).strip_prefix("tunnel") {
                if let Ok(tid) = rest.parse::<u16>() {
                    let Some(tun) = dev.tunnel(tid) else {
                        result.message = format!("{}: tunnel{tid} не найден", dev.name);
                        return result;
                    };
                    result.tunnel = true;
                    // IPsec поверх GRE: crypto map может стоять на физическом
                    // порту — источнике туннеля (см. ipsec_check).
                    match ipsec_check(topo, dev.id, iface, flow_src, dst_ip) {
                        Ok(enc) => {
                            if enc {
                                result.encrypted = true;
                            }
                        }
                        Err(e) => {
                            result.message = e;
                            return result;
                        }
                    }
                    match tunnel_up(topo, dev.id, tun) {
                        Ok(remote_id) => {
                            if let Some(rd) = topo.device(remote_id) {
                                result.hops.push(HopInfo {
                                    dev: dev.id,
                                    name: dev.name.clone(),
                                    ip: Some(sip),
                                    note: format!("инкапсуляция GRE -> {}", tun.dest.unwrap_or(Ipv4Addr::UNSPECIFIED)),
                                });
                                for id in l2_path(topo, &l2, current, remote_id)
                                    .unwrap_or_default()
                                    .iter()
                                    .skip(1)
                                {
                                    result.path.push(*id);
                                }
                                current = rd.id;
                                continue;
                            }
                        }
                        Err(e) => {
                            result.message = e;
                            return result;
                        }
                    }
                }
            }
        }

        // Маршрут через шлюз.
        let next_hop = match (route.via, route.dest.prefix) {
            (Some(v), _) => Some(v),
            (None, 0) => None,
            (None, _) => Some(dst_ip),
        };
        let Some(next_hop) = next_hop else {
            result.message = format!("{}: шлюз не задан для {}", dev.name, dst_ip);
            return result;
        };
        // Интерфейс выхода: из маршрута либо по connected-сети до next hop.
        let egress = route
            .iface
            .clone()
            .or_else(|| dev.local_route(next_hop).map(|(_, i)| i))
            .unwrap_or_default();
        let mut iter_nat_note = String::new();
        if nat_inbound_drop(dev, flow_src, dst_ip, &egress) {
            result.message = format!(
                "NAT ({}): входящий пакет {} -> {} отброшен — нет активной сессии трансляции",
                dev.name, flow_src, dst_ip
            );
            return result;
        }
        if let Some((outside_ip, desc)) = nat_translate(dev, flow_src, dst_ip, &egress) {
            if !result.nat.contains(&desc) {
                result.nat.push(desc.clone());
            }
            iter_nat_note = desc;
            flow_src = outside_ip;
        }
        if let Some(deny) = find_acl_deny(topo, dev.id, &egress, false, flow_src, dst_ip, "icmp") {
            result.message = deny;
            return result;
        }
        match ipsec_check(topo, dev.id, &egress, flow_src, dst_ip) {
            Ok(enc) => {
                if enc {
                    result.encrypted = true;
                }
            }
            Err(e) => {
                result.message = e;
                return result;
            }
        }
        let Some((next_id, next_iface)) = owner_of_ip(topo, next_hop) else {
            result.message = format!(
                "{}: {} недостижим (нет ARP/маршрута)",
                dev.name, next_hop
            );
            return result;
        };
        if let Some(deny) = find_acl_deny(topo, next_id, &next_iface, true, flow_src, dst_ip, "icmp") {
            result.message = deny;
            return result;
        }
        let dom_a = iface_domain(topo, &l2, dev.id, &egress);
        let dom_b = iface_domain(topo, &l2, next_id, &next_iface);
        let same = match (dom_a, dom_b) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        };
        if !same {
            result.message = format!(
                "{}: шлюз {} вне локального сегмента",
                dev.name, next_hop
            );
            return result;
        }
        result.hops.push(HopInfo {
            dev: dev.id,
            name: dev.name.clone(),
            ip: Some(sip),
            note: if iter_nat_note.is_empty() { format!("-> {next_hop}") } else { format!("-> {next_hop} · {iter_nat_note}") },
        });
        if let Some(path) = l2_path(topo, &l2, current, next_id) {
            for id in path.iter().skip(1) {
                result.path.push(*id);
            }
        }
        result.rtt_ms += 1;
        current = next_id;
    }
}

#[derive(Clone, Debug)]
pub struct TraceHop {
    pub ttl: u32,
    pub name: String,
    pub ip: Option<Ipv4Addr>,
}

pub fn simulate_traceroute(
    topo: &Topology,
    src_dev: DevId,
    dst_ip: Ipv4Addr,
) -> (bool, Vec<TraceHop>, String) {
    let r = simulate_ping(topo, src_dev, dst_ip, None);
    let mut hops = Vec::new();
    let mut seen = HashSet::new();
    for h in &r.hops {
        if seen.insert(h.dev) {
            hops.push(TraceHop {
                ttl: hops.len() as u32 + 1,
                name: h.name.clone(),
                ip: h.ip,
            });
        }
    }
    // Промежуточные устройства (коммутаторы) в traceroute не отвечают, но
    // маршрутизаторы из path добавляем при отсутствии в hops.
    for id in &r.path {
        if let Some(d) = topo.device(*id) {
            if d.kind.is_router() && seen.insert(*id) {
                hops.push(TraceHop {
                    ttl: hops.len() as u32 + 1,
                    name: d.name.clone(),
                    ip: d.l3_ifaces().first().map(|(_, n)| n.addr),
                });
            }
        }
    }
    (r.success, hops, r.message)
}

// ---------------------------------------------------------------------------
// Вспомогательные функции для CLI/UI
// ---------------------------------------------------------------------------

pub fn cdp_neighbors(topo: &Topology, dev: DevId) -> Vec<(String, String, String, String)> {
    // (имя соседа, локальный порт, порт соседа, модель)
    let mut out = Vec::new();
    if let Some(d) = topo.device(dev) {
        for l in topo.links.iter().filter(|l| l.touches(dev)) {
            let (lp, rid, rp) = if l.a.dev == dev {
                (l.a.port, l.b.dev, l.b.port)
            } else {
                (l.b.port, l.a.dev, l.a.port)
            };
            if let Some(r) = topo.device(rid) {
                out.push((
                    r.name.clone(),
                    d.ports[lp].name.clone(),
                    r.ports[rp].name.clone(),
                    r.model().to_string(),
                ));
            }
        }
    }
    out
}

pub fn mac_table(topo: &Topology, dev: DevId) -> Vec<(String, u16, String, String)> {
    // (mac, vlan, порт, тип)
    let mut out = Vec::new();
    if let Some(d) = topo.device(dev) {
        if !d.kind.is_switch() {
            return out;
        }
        for l in topo.links.iter().filter(|l| l.touches(dev)) {
            let (lp, rid, rp) = if l.a.dev == dev {
                (l.a.port, l.b.dev, l.b.port)
            } else {
                (l.b.port, l.a.dev, l.a.port)
            };
            if let Some(r) = topo.device(rid) {
                let vlan = match &d.ports[lp].mode {
                    PortMode::Access(v) => *v,
                    PortMode::Trunk { native, .. } => *native,
                    PortMode::Routed => 0,
                };
                if vlan == 0 {
                    continue;
                }
                out.push((
                    r.ports[rp].mac.clone(),
                    vlan,
                    d.ports[lp].name.clone(),
                    "dynamic".to_string(),
                ));
            }
        }
    }
    out
}

/// Кто «отвечает» по SNMP: просто проверяем доступность агента.
pub fn snmp_reachable(topo: &Topology, dev: DevId) -> bool {
    topo.device(dev).map(|d| d.snmp.enabled).unwrap_or(false)
}

pub fn device_by_ip(topo: &Topology, ip: Ipv4Addr) -> Option<DevId> {
    owner_of_ip(topo, ip).map(|(id, _)| id)
}

pub fn interface_owner(topo: &Topology, dev: DevId, ip: Ipv4Addr) -> Option<String> {
    topo.device(dev)?
        .l3_ifaces()
        .into_iter()
        .find(|(_, n)| n.contains(ip))
        .map(|(i, _)| i)
}

// ---------------------------------------------------------------------------
// Сервисы сервера (DHCP, DNS, HTTP, IoT) и почта
// ---------------------------------------------------------------------------

/// IP сервера/шлюза (первый L3-интерфейс).
pub fn server_ip(dev: &Device) -> Option<Ipv4Addr> {
    dev.l3_ifaces().first().map(|(_, n)| n.addr)
}

pub fn is_service_server(dev: &Device) -> bool {
    dev.kind.is_server() || dev.kind.is_iot_gateway()
}

/// Разрешение имени через DNS-серверы топологии (или прямой IP).
pub fn dns_lookup(topo: &Topology, host: &str) -> Option<Ipv4Addr> {
    let host = host.trim().trim_end_matches('.');
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return Some(ip);
    }
    let h = host.to_ascii_lowercase();
    for d in topo.devices.values() {
        if !is_service_server(d) || !d.server.dns.enabled {
            continue;
        }
        for (name, ip) in &d.server.dns.records {
            if name.trim_end_matches('.').eq_ignore_ascii_case(&h) {
                return Some(*ip);
            }
        }
    }
    None
}

/// Запись DNS для сервера (используется при регистрации IoT).
pub fn dns_record_for(topo: &Topology, server: DevId) -> Option<(String, Ipv4Addr)> {
    let d = topo.device(server)?;
    let ip = server_ip(d)?;
    for s in topo.devices.values() {
        if !s.server.dns.enabled {
            continue;
        }
        for (name, rip) in &s.server.dns.records {
            if *rip == ip {
                return Some((name.clone(), *rip));
            }
        }
    }
    None
}

/// DHCP: выдать клиенту адрес из пула сервера в том же L2-сегменте.
pub fn dhcp_assign(topo: &mut Topology, client: DevId) -> Result<String, String> {
    let mac = topo
        .device(client)
        .and_then(|c| c.ports.first().map(|p| p.mac.clone()))
        .unwrap_or_default();
    let l2 = L2Map::build(topo);
    let cdom: Vec<usize> = topo
        .device(client)
        .map(|c| {
            c.ports
                .iter()
                .enumerate()
                .flat_map(|(i, _)| l2.port_domains(client, i).iter().copied())
                .collect()
        })
        .unwrap_or_default();
    let mut chosen: Option<DevId> = None;
    for s in topo.devices.values() {
        if !is_service_server(s) || !s.server.dhcp.enabled {
            continue;
        }
        let doms: Vec<usize> = s
            .ports
            .iter()
            .enumerate()
            .flat_map(|(i, _)| l2.port_domains(s.id, i).iter().copied())
            .collect();
        if doms.iter().any(|d| cdom.contains(d)) {
            chosen = Some(s.id);
            break;
        }
    }
    let srv_id = chosen.ok_or("В этом сегменте нет DHCP-сервера")?;
    let (sip, pool) = {
        let srv = topo.device(srv_id).ok_or("сервер не найден")?;
        (
            server_ip(srv).ok_or("У DHCP-сервера нет IP-адреса")?,
            srv.server.dhcp.clone(),
        )
    };
    let base = u32::from(pool.network.network());
    let mask = u32::from(pool.network.mask());
    let bcast = base | !mask;

    let mut used: HashSet<u32> = HashSet::new();
    for d in topo.devices.values() {
        for (_, n) in d.l3_ifaces() {
            used.insert(u32::from(n.addr));
        }
        for (_, ip) in &d.server.dhcp.leases {
            used.insert(u32::from(*ip));
        }
    }
    if let Some(g) = pool.gateway {
        used.insert(u32::from(g));
    }
    if let Some(dn) = pool.dns {
        used.insert(u32::from(dn));
    }
    let start = u32::from(pool.start).max(base + 1);
    let mut ip = None;
    for off in 0..pool.size.max(1) as u32 {
        let cand = start.saturating_add(off);
        if cand >= bcast {
            break;
        }
        if !used.contains(&cand) {
            ip = Some(Ipv4Addr::from(cand));
            break;
        }
    }
    let ip = ip.ok_or("Пул DHCP исчерпан")?;

    if let Some(d) = topo.device_mut(client) {
        if let Some(p) = d.ports.first_mut() {
            p.ip = Some(Ipv4Net::new(ip, pool.network.prefix));
            d.gateway = Some(pool.gateway.unwrap_or(sip));
            d.dns = Some(pool.dns.unwrap_or(sip));
        }
    }
    if let Some(s) = topo.device_mut(srv_id) {
        s.server.dhcp.leases.retain(|(m, _)| *m != mac);
        s.server.dhcp.leases.push((mac, ip));
    }
    let srv_name = topo
        .device(srv_id)
        .map(|d| d.name.clone())
        .unwrap_or_default();
    Ok(format!(
        "DHCP: получен {ip}/{} от {} ({})",
        pool.network.prefix, srv_name, sip
    ))
}

#[derive(Clone, Debug)]
pub struct HttpPage {
    pub title: String,
    pub body: String,
    pub iot: bool,
}

/// Список IoT-устройств, зарегистрированных на сервере/шлюзе.
pub fn iot_devices_of(topo: &Topology, server: DevId) -> Vec<DevId> {
    topo.devices
        .values()
        .filter(|d| d.iot.server == Some(server) && d.iot.registered)
        .map(|d| d.id)
        .collect()
}

/// Регистрация IoT-устройства на сервере/шлюзе.
/// Требуется DNS-запись имени сервера и IP-связность.
pub fn iot_register(topo: &mut Topology, dev: DevId, server: DevId) -> Result<(), String> {
    let (is_iot, has_ip) = match topo.device(dev) {
        Some(d) => (d.kind.is_iot(), !d.l3_ifaces().is_empty()),
        None => return Err("устройство не найдено".to_string()),
    };
    if !is_iot {
        return Err("Регистрация доступна только IoT-устройствам".to_string());
    }
    let (srv_iot, sip, sname, is_srv) = match topo.device(server) {
        Some(s) => (
            s.server.iot.enabled,
            server_ip(s).ok_or("У сервера нет IP-адреса")?,
            s.name.clone(),
            is_service_server(s),
        ),
        None => return Err("сервер не найден".to_string()),
    };
    if !is_srv {
        return Err("Выберите сервер или Home Gateway".to_string());
    }
    if !srv_iot {
        return Err("На сервере не включён IoT-сервис".to_string());
    }
    let dns_ok = dns_lookup(topo, &sname) == Some(sip) || dns_record_for(topo, server).is_some();
    if !dns_ok {
        return Err(format!(
            "DNS: добавьте запись «{sname} → {sip}» на DNS-сервере и включите DNS"
        ));
    }
    if !has_ip {
        return Err("Сначала настройте IP-адрес устройства (статически или по DHCP)".to_string());
    }
    if !simulate_ping(topo, dev, sip, None).success {
        return Err("Нет связности с сервером — проверьте адресацию и VLAN".to_string());
    }
    if let Some(d) = topo.device_mut(dev) {
        d.iot.server = Some(server);
        d.iot.registered = true;
        if d.iot.thing.is_empty() {
            d.iot.thing = d.kind.title_ru().to_string();
        }
        if d.iot.state.is_empty() {
            d.iot.state = "off".to_string();
        }
    }
    Ok(())
}

/// Управление IoT-устройством через браузер (Remote Control API).
pub fn iot_toggle(topo: &mut Topology, dev: DevId) -> Result<String, String> {
    let (server, remote_ok, old_state, name) = match topo.device(dev) {
        Some(d) => (
            d.iot.server,
            d.iot.remote_control,
            d.iot.state.clone(),
            d.name.clone(),
        ),
        None => return Err("устройство не найдено".to_string()),
    };
    let Some(server) = server else {
        return Err("Устройство не зарегистрировано".to_string());
    };
    let (iot_on, api_on) = match topo.device(server) {
        Some(s) => (s.server.iot.enabled, s.server.iot.remote_api),
        None => return Err("сервер не найден".to_string()),
    };
    if !iot_on {
        return Err("IoT-сервис на сервере выключен".to_string());
    }
    if !api_on || !remote_ok {
        return Err(
            "Remote Control API ограничен (CPT 9.0.0): включите API на сервере и Remote Control у вещи"
                .to_string(),
        );
    }
    let new_state = if old_state == "on" { "off" } else { "on" };
    if let Some(d) = topo.device_mut(dev) {
        d.iot.state = new_state.to_string();
    }
    Ok(format!("{name} → {new_state}"))
}

/// Чтение состояния датчика (без Remote API).
pub fn iot_read(topo: &Topology, dev: DevId) -> Result<String, String> {
    let d = topo.device(dev).ok_or("устройство не найдено")?;
    if !d.iot.registered {
        return Err("Устройство не зарегистрировано на IoT-сервере".to_string());
    }
    let v = match d.kind {
        DevKind::IotCamera => "поток: 1280x720, online",
        DevKind::IotSensor => "температура +23.4 °C, влажность 41%",
        DevKind::IotThermostat => "уставка 22 °C",
        DevKind::IotLight => "яркость 80%",
        _ => "нет данных",
    };
    Ok(format!("{}: {v} (состояние {})", d.name, d.iot.state))
}

/// HTTP-запрос из браузера клиента.
pub fn http_get(topo: &Topology, client: DevId, url: &str) -> Result<HttpPage, String> {
    let raw = url.trim();
    let no_scheme = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
        .unwrap_or(raw);
    let no_scheme = no_scheme.split('#').next().unwrap_or("");
    let (host, path) = match no_scheme.split_once('/') {
        Some((h, p)) => (h, p),
        None => (no_scheme, ""),
    };
    let host = host.split(':').next().unwrap_or(host);
    if host.is_empty() {
        return Err("Введите адрес: http://<сервер>/".to_string());
    }
    let ip = dns_lookup(topo, host).ok_or_else(|| {
        format!("Не удалось разрешить имя «{host}» — проверьте DNS-запись")
    })?;
    let srv = topo
        .devices
        .values()
        .find(|d| is_service_server(d) && server_ip(d) == Some(ip))
        .ok_or_else(|| format!("Сервер {ip} не найден"))?;
    if !srv.server.http.enabled {
        return Err(format!("На {} выключен HTTP-сервис", srv.name));
    }
    let c = topo.device(client).ok_or("клиент не найден")?;
    if route_lookup(topo, client, ip).is_none() {
        return Err(format!("Нет маршрута до {ip}"));
    }
    let _ = c;
    let path_norm = path.trim_start_matches('/');
    if (path_norm == "iot" || path_norm == "iot.html") && srv.server.iot.enabled {
        let mut body = String::new();
        let devices = iot_devices_of(topo, srv.id);
        body.push_str(&format!(
            "IoT Server: {}\nУстройств на сервере: {}\n\n",
            srv.name,
            devices.len()
        ));
        for id in devices {
            if let Some(d) = topo.device(id) {
                match iot_read(topo, id) {
                    Ok(v) => body.push_str(&format!("• {v}\n")),
                    Err(e) => body.push_str(&format!("• {}: {e}\n", d.name)),
                }
            }
        }
        body.push_str(
            "\nСтраница управления. Для изменения состояния включите\n\
             Remote Control API и Remote Control у устройства.",
        );
        return Ok(HttpPage {
            title: format!("{} — IoT", srv.name),
            body,
            iot: true,
        });
    }
    let page = srv
        .server
        .http
        .pages
        .iter()
        .find(|p| {
            let pp = p.path.trim_start_matches('/');
            path_norm.is_empty() && (pp == "index.html" || pp.is_empty())
                || pp == path_norm
        })
        .cloned();
    match page {
        Some(p) => Ok(HttpPage {
            title: format!("{} — {}", srv.name, p.title),
            body: p.body,
            iot: false,
        }),
        None => Err(format!("404: страница /{path_norm} не найдена")),
    }
}

/// Отправка письма через почтовый сервер.
pub fn send_email(
    topo: &mut Topology,
    from: DevId,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<String, String> {
    let srv = topo
        .devices
        .values()
        .find(|d| d.server.email.enabled)
        .map(|d| d.id)
        .ok_or("В топологии нет сервера с включённым Email")?;
    let srv_name = topo.device(srv).map(|d| d.name.clone()).unwrap_or_default();
    let domain = topo
        .device(srv)
        .map(|d| d.server.email.domain.clone())
        .unwrap_or_default();
    let from_addr = format!("{}@{}", topo.device(from).map(|d| d.name.clone()).unwrap_or_default(), domain);
    let to = to.trim();
    if !to.contains('@') {
        return Err("Адрес получателя: user@domain".to_string());
    }
    if let Some(s) = topo.device_mut(srv) {
        let id = s.server.email.messages.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        s.server.email.messages.push(Mail {
            id,
            from: from_addr,
            to: to.to_string(),
            subject: subject.to_string(),
            body: body.to_string(),
        });
        let _ = srv_name;
        return Ok(format!("Письмо отправлено на {to}"));
    }
    Err("Не удалось отправить".to_string())
}

/// Входящие письма устройства.
pub fn device_mail(topo: &Topology, dev: DevId) -> Vec<Mail> {
    let Some(d) = topo.device(dev) else {
        return Vec::new();
    };
    let (domain, messages) = topo
        .devices
        .values()
        .find(|s| s.server.email.enabled)
        .map(|s| (s.server.email.domain.clone(), s.server.email.messages.clone()))
        .unwrap_or_default();
    let me = format!("{}@{}", d.name, domain).to_ascii_lowercase();
    messages
        .into_iter()
        .filter(|m| m.to.to_ascii_lowercase() == me || m.from.to_ascii_lowercase() == me)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab() -> (Topology, DevId, DevId, DevId) {
        let mut t = Topology::empty();
        let r1 = t.add_device(DevKind::Esr10, (0.0, 0.0));
        let s1 = t.add_device(DevKind::Mes2408, (100.0, 0.0));
        let pc1 = t.add_device(DevKind::Pc, (200.0, 0.0));
        // R1 gi1/0/1 -> SW gi1/0/1
        t.connect(
            Endpoint { dev: r1, port: 0 },
            Endpoint { dev: s1, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        // SW gi1/0/2 -> PC eth0
        t.connect(
            Endpoint { dev: s1, port: 1 },
            Endpoint { dev: pc1, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.device_mut(r1).unwrap().ports[0].ip = Some(Ipv4Net::parse("192.168.1.1/24").unwrap());
        t.device_mut(s1).unwrap().ports[0].mode = PortMode::Access(1);
        t.device_mut(pc1).unwrap().ports[0].ip = Some(Ipv4Net::parse("192.168.1.10/24").unwrap());
        t.device_mut(pc1).unwrap().gateway = Some(Ipv4Addr::new(192, 168, 1, 1));
        (t, r1, s1, pc1)
    }

    /// Два ПК в разных access-VLAN на одном коммутаторе не должны
    /// «пинговаться» напрямую.
    #[test]
    fn rip_v2_routes_between_routers() {
        let mut t = Topology::empty();
        let r1 = t.add_device(DevKind::Esr10, (0.0, 0.0));
        let r2 = t.add_device(DevKind::Esr10, (250.0, 0.0));
        let p1 = t.add_device(DevKind::Pc, (-150.0, 150.0));
        let p2 = t.add_device(DevKind::Pc, (400.0, 150.0));
        t.connect(
            Endpoint { dev: r1, port: 0 },
            Endpoint { dev: p1, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: r1, port: 1 },
            Endpoint { dev: r2, port: 0 },
            CableType::Crossover,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: r2, port: 1 },
            Endpoint { dev: p2, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        if let Some(d) = t.device_mut(r1) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 1), 24));
            d.ports[1].ip = Some(Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 1), 30));
            d.rip.enabled = true;
            d.rip.version = 2;
            d.rip.networks.push(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 0), 24));
            d.rip.networks.push(Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 0), 30));
        }
        if let Some(d) = t.device_mut(r2) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 2), 30));
            d.ports[1].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 2, 1), 24));
            d.rip.enabled = true;
            d.rip.version = 2;
            d.rip.networks.push(Ipv4Net::new(Ipv4Addr::new(192, 168, 2, 0), 24));
            d.rip.networks.push(Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 0), 30));
        }
        if let Some(d) = t.device_mut(p1) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 10), 24));
            d.gateway = Some(Ipv4Addr::new(192, 168, 1, 1));
        }
        if let Some(d) = t.device_mut(p2) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 2, 10), 24));
            d.gateway = Some(Ipv4Addr::new(192, 168, 2, 1));
        }
        let routes = rip_routes(&t, r1);
        assert!(
            routes.iter().any(|r| r.dest.contains(Ipv4Addr::new(192, 168, 2, 10))),
            "RIP должен выучить сеть за R2: {routes:?}"
        );
        let r = simulate_ping(&t, p1, Ipv4Addr::new(192, 168, 2, 10), None);
        assert!(r.success, "ping через RIP: {}", r.message);

        // без RIP маршрута нет
        if let Some(d) = t.device_mut(r2) {
            d.rip.enabled = false;
        }
        let bad = simulate_ping(&t, p1, Ipv4Addr::new(192, 168, 2, 10), None);
        assert!(!bad.success, "без RIP пакет не должен пройти");
    }

    fn service_lab() -> (Topology, DevId, DevId, DevId, DevId) {
        let mut t = Topology::empty();
        let srv = t.add_device(DevKind::Server, (0.0, 0.0));
        let sw = t.add_device(DevKind::Mes2408, (0.0, 150.0));
        let pc = t.add_device(DevKind::Pc, (-120.0, 300.0));
        let cam = t.add_device(DevKind::IotCamera, (120.0, 300.0));
        t.connect(
            Endpoint { dev: sw, port: 0 },
            Endpoint { dev: srv, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: sw, port: 1 },
            Endpoint { dev: pc, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: sw, port: 2 },
            Endpoint { dev: cam, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        if let Some(d) = t.device_mut(srv) {
            d.name = "srv".to_string();
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 10), 24));
            d.server.dhcp.enabled = true;
            d.server.dhcp.network = Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 0), 24);
            d.server.dhcp.start = Ipv4Addr::new(192, 168, 1, 100);
            d.server.dhcp.size = 10;
            d.server.dhcp.gateway = Some(Ipv4Addr::new(192, 168, 1, 1));
            d.server.dhcp.dns = Some(Ipv4Addr::new(192, 168, 1, 10));
            d.server.dns.enabled = true;
            d.server.dns.records.push(("srv".to_string(), Ipv4Addr::new(192, 168, 1, 10)));
            d.server.http.enabled = true;
            d.server.iot.enabled = true;
            d.server.iot.remote_api = true;
            d.server.email.enabled = true;
            d.server.email.domain = "nts.local".to_string();
        }
        if let Some(d) = t.device_mut(cam) {
            d.name = "cam".to_string();
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 50), 24));
            d.dns = Some(Ipv4Addr::new(192, 168, 1, 10));
        }
        (t, srv, sw, pc, cam)
    }

    #[test]
    fn server_services_dhcp_dns_http() {
        let (mut t, _srv, _sw, pc, _cam) = service_lab();
        let msg = dhcp_assign(&mut t, pc).expect("DHCP должен выдать адрес");
        assert!(msg.contains("192.168.1.100"), "{msg}");
        let d = t.device(pc).unwrap();
        assert_eq!(d.ports[0].ip.unwrap().addr, Ipv4Addr::new(192, 168, 1, 100));
        assert_eq!(d.gateway, Some(Ipv4Addr::new(192, 168, 1, 1)));
        assert_eq!(dns_lookup(&t, "srv"), Some(Ipv4Addr::new(192, 168, 1, 10)));
        assert!(dns_lookup(&t, "nope").is_none());
        let page = http_get(&t, pc, "http://srv/").expect("HTTP index");
        assert!(page.body.contains("NTS"), "{}", page.body);
        let iot = http_get(&t, pc, "http://srv/iot").expect("IoT page");
        assert!(iot.iot);
    }

    #[test]
    fn iot_registration_requires_dns_and_remote_api() {
        let (mut t, srv, _sw, _pc, cam) = service_lab();
        // без DNS-записи регистрация не проходит
        if let Some(d) = t.device_mut(srv) {
            d.server.dns.records.clear();
        }
        let err = iot_register(&mut t, cam, srv).unwrap_err();
        assert!(err.contains("DNS"), "{err}");
        // добавляем запись — регистрация успешна
        if let Some(d) = t.device_mut(srv) {
            d.server.dns.records.push(("srv".to_string(), Ipv4Addr::new(192, 168, 1, 10)));
        }
        iot_register(&mut t, cam, srv).expect("регистрация");
        assert!(t.device(cam).unwrap().iot.registered);
        assert_eq!(iot_devices_of(&t, srv), vec![cam]);
        let m = iot_toggle(&mut t, cam).expect("remote api включён");
        assert!(m.contains("on"));
        // выключаем Remote Control API — управление недоступно
        if let Some(d) = t.device_mut(srv) {
            d.server.iot.remote_api = false;
        }
        assert!(iot_toggle(&mut t, cam).is_err());
        assert!(iot_read(&t, cam).is_ok());
    }

    #[test]
    fn email_between_pc_and_iot() {
        let (mut t, _srv, _sw, pc, cam) = service_lab();
        send_email(&mut t, pc, "cam@nts.local", "Test", "Hello").expect("send");
        let inbox = device_mail(&t, cam);
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].subject, "Test");
    }

    #[test]
    fn home_gateway_bridges_iot_devices() {
        let mut t = Topology::empty();
        let srv = t.add_device(DevKind::Server, (0.0, 0.0));
        let sw = t.add_device(DevKind::Mes2408, (0.0, 150.0));
        let gw = t.add_device(DevKind::HomeGateway, (250.0, 150.0));
        let sensor = t.add_device(DevKind::IotSensor, (400.0, 150.0));
        for (a, ap, b, bp) in [
            (srv, 0usize, sw, 0usize),
            (sw, 1, gw, 0),
            (gw, 1, sensor, 0),
        ] {
            t.connect(
                Endpoint { dev: a, port: ap },
                Endpoint { dev: b, port: bp },
                CableType::Straight,
            )
            .unwrap();
        }
        if let Some(d) = t.device_mut(srv) {
            d.name = "srv".to_string();
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 10), 24));
            d.server.dns.enabled = true;
            d.server.dns.records.push(("gw".to_string(), Ipv4Addr::new(192, 168, 1, 1)));
            d.server.dns.records.push(("srv".to_string(), Ipv4Addr::new(192, 168, 1, 10)));
            d.server.iot.enabled = true;
            d.server.iot.remote_api = true;
        }
        if let Some(d) = t.device_mut(sw) {
            d.ports[0].mode = PortMode::Access(10);
            d.ports[1].mode = PortMode::Access(10);
        }
        if let Some(d) = t.device_mut(gw) {
            d.name = "gw".to_string();
            for p in &mut d.ports {
                p.mode = PortMode::Access(10);
            }
            d.ensure_vlan(10).ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 1), 24));
            d.server.iot.enabled = true;
        }
        if let Some(d) = t.device_mut(sensor) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 50), 24));
            d.dns = Some(Ipv4Addr::new(192, 168, 1, 10));
        }
        iot_register(&mut t, sensor, gw).expect("регистрация через Home Gateway");
        assert!(t.device(sensor).unwrap().iot.registered);
        iot_register(&mut t, sensor, srv).expect("регистрация на сервере через шлюз");
        assert_eq!(t.device(sensor).unwrap().iot.server, Some(srv));
    }

    #[test]
    fn same_vlan_without_trunk_via_cli() {
        use crate::cli::CliSession;
        let mut t = Topology::empty();
        let sw = t.add_device(DevKind::Mes2408, (0.0, 0.0));
        let pc1 = t.add_device(DevKind::Pc, (-100.0, 150.0));
        let pc2 = t.add_device(DevKind::Pc, (100.0, 150.0));
        t.connect(
            Endpoint { dev: sw, port: 0 },
            Endpoint { dev: pc1, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: sw, port: 1 },
            Endpoint { dev: pc2, port: 0 },
            CableType::Straight,
        )
        .unwrap();

        let mut s = CliSession::new(&t, sw);
        s.execute(&mut t, "enable");
        s.execute(&mut t, "configure terminal");
        s.execute(&mut t, "vlan 100");
        s.execute(&mut t, "name OFFICE");
        s.execute(&mut t, "exit");
        for port in ["gi1/0/1", "gi1/0/2"] {
            s.execute(&mut t, &format!("interface {port}"));
            s.execute(&mut t, "switchport mode access");
            s.execute(&mut t, "switchport access vlan 100");
            s.execute(&mut t, "exit");
        }
        for (id, ip) in [
            (pc1, "192.168.100.10"),
            (pc2, "192.168.100.20"),
        ] {
            let mut sp = CliSession::new(&t, id);
            sp.execute(&mut t, "enable");
            sp.execute(&mut t, "configure terminal");
            sp.execute(&mut t, "interface eth0");
            sp.execute(&mut t, &format!("ip address {ip} 255.255.255.0"));
            sp.execute(&mut t, "exit");
        }
        assert_eq!(
            t.device(sw).unwrap().ports[0].mode,
            PortMode::Access(100)
        );
        let r = simulate_ping(&t, pc1, Ipv4Addr::new(192, 168, 100, 20), None);
        assert!(r.success, "один VLAN без trunk должен работать: {}", r.message);
    }

    #[test]
    fn trunk_extends_same_vlan_and_isolates_others() {
        let mut t = Topology::empty();
        let s1 = t.add_device(DevKind::Mes2408, (0.0, 0.0));
        let s2 = t.add_device(DevKind::Mes2408, (220.0, 0.0));
        let p1 = t.add_device(DevKind::Pc, (0.0, 120.0));
        let p2 = t.add_device(DevKind::Pc, (220.0, 120.0));
        let p3 = t.add_device(DevKind::Pc, (220.0, 240.0));
        for (dev, port) in [(p1, 0usize), (p2, 0), (p3, 0)] {
            let _ = dev;
            let _ = port;
        }
        t.connect(
            Endpoint { dev: s1, port: 0 },
            Endpoint { dev: p1, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: s2, port: 0 },
            Endpoint { dev: p2, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: s2, port: 2 },
            Endpoint { dev: p3, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: s1, port: 1 },
            Endpoint { dev: s2, port: 1 },
            CableType::Crossover,
        )
        .unwrap();
        if let Some(d) = t.device_mut(s1) {
            d.ports[0].mode = PortMode::Access(10);
            d.ports[1].mode = PortMode::Trunk {
                native: 1,
                allowed: vec![10, 20],
            };
        }
        if let Some(d) = t.device_mut(s2) {
            d.ports[0].mode = PortMode::Access(10);
            d.ports[1].mode = PortMode::Trunk {
                native: 1,
                allowed: vec![10, 20],
            };
            d.ports[2].mode = PortMode::Access(20);
        }
        for (id, ip) in [
            (p1, Ipv4Addr::new(192, 168, 1, 10)),
            (p2, Ipv4Addr::new(192, 168, 1, 11)),
            (p3, Ipv4Addr::new(192, 168, 1, 12)),
        ] {
            if let Some(d) = t.device_mut(id) {
                d.ports[0].ip = Some(Ipv4Net::new(ip, 24));
            }
        }
        let same = simulate_ping(&t, p1, Ipv4Addr::new(192, 168, 1, 11), None);
        assert!(same.success, "VLAN10 через trunk должен работать: {}", same.message);
        let other = simulate_ping(&t, p1, Ipv4Addr::new(192, 168, 1, 12), None);
        assert!(!other.success, "VLAN20 не должен быть виден: {}", other.message);
    }

    /// Router-on-a-stick поверх trunk: несколько SVI на одном транке,
    /// маршрутизация между VLAN.
    #[test]
    fn router_on_a_stick_over_trunk() {
        let mut t = Topology::empty();
        let sw = t.add_device(DevKind::Mes2408, (0.0, 0.0));
        let r1 = t.add_device(DevKind::Esr100, (220.0, 0.0));
        let p1 = t.add_device(DevKind::Pc, (0.0, 150.0));
        let p2 = t.add_device(DevKind::Pc, (0.0, 260.0));
        t.connect(
            Endpoint { dev: sw, port: 0 },
            Endpoint { dev: p1, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: sw, port: 1 },
            Endpoint { dev: p2, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: sw, port: 2 },
            Endpoint { dev: r1, port: 0 },
            CableType::Crossover,
        )
        .unwrap();
        if let Some(d) = t.device_mut(sw) {
            d.ports[0].mode = PortMode::Access(10);
            d.ports[1].mode = PortMode::Access(20);
            d.ports[2].mode = PortMode::Trunk {
                native: 1,
                allowed: vec![10, 20],
            };
        }
        if let Some(d) = t.device_mut(r1) {
            d.ports[0].mode = PortMode::Trunk {
                native: 1,
                allowed: vec![10, 20],
            };
            d.ensure_vlan(10).ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 10, 1), 24));
            d.ensure_vlan(20).ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 20, 1), 24));
        }
        if let Some(d) = t.device_mut(p1) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 10, 10), 24));
            d.gateway = Some(Ipv4Addr::new(192, 168, 10, 1));
        }
        if let Some(d) = t.device_mut(p2) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 20, 10), 24));
            d.gateway = Some(Ipv4Addr::new(192, 168, 20, 1));
        }
        let r = simulate_ping(&t, p1, Ipv4Addr::new(192, 168, 20, 10), None);
        assert!(r.success, "маршрутизация между VLAN через SVI: {}", r.message);
        let gw = simulate_ping(&t, p1, Ipv4Addr::new(192, 168, 10, 1), None);
        assert!(gw.success, "шлюз своего VLAN: {}", gw.message);
    }

    #[test]
    fn pc_reaches_gateway_through_access_port() {
        let mut t = Topology::empty();
        let sw = t.add_device(DevKind::Mes2408, (100.0, 0.0));
        let r1 = t.add_device(DevKind::Esr100, (100.0, -150.0));
        let pc = t.add_device(DevKind::Pc, (100.0, 150.0));
        t.connect(
            Endpoint { dev: sw, port: 0 },
            Endpoint { dev: r1, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: sw, port: 1 },
            Endpoint { dev: pc, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        if let Some(d) = t.device_mut(sw) {
            d.ports[0].mode = PortMode::Access(10);
            d.ports[1].mode = PortMode::Access(10);
        }
        if let Some(d) = t.device_mut(r1) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 10, 1), 24));
        }
        if let Some(d) = t.device_mut(pc) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 10, 10), 24));
            d.gateway = Some(Ipv4Addr::new(192, 168, 10, 1));
        }
        let r = simulate_ping(&t, pc, Ipv4Addr::new(192, 168, 10, 1), None);
        assert!(r.success, "ПК должен видеть шлюз в своём VLAN: {}", r.message);
        let back = simulate_ping(&t, r1, Ipv4Addr::new(192, 168, 10, 10), None);
        assert!(back.success, "ответ от шлюза к ПК: {}", back.message);
    }

    #[test]
    fn vlan_isolation_on_one_switch() {
        let mut t = Topology::empty();
        let sw = t.add_device(DevKind::Mes2408, (100.0, 0.0));
        let p1 = t.add_device(DevKind::Pc, (0.0, 100.0));
        let p2 = t.add_device(DevKind::Pc, (200.0, 100.0));
        t.connect(
            Endpoint { dev: sw, port: 0 },
            Endpoint { dev: p1, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: sw, port: 1 },
            Endpoint { dev: p2, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        if let Some(d) = t.device_mut(sw) {
            d.ports[0].mode = PortMode::Access(10);
            d.ports[1].mode = PortMode::Access(20);
        }
        if let Some(d) = t.device_mut(p1) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 10), 24));
        }
        if let Some(d) = t.device_mut(p2) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 20), 24));
        }
        let r = simulate_ping(&t, p1, Ipv4Addr::new(192, 168, 1, 20), None);
        assert!(!r.success, "разные VLAN не должны видеть друг друга: {}", r.message);

        // В одном VLAN — должны.
        if let Some(d) = t.device_mut(sw) {
            d.ports[1].mode = PortMode::Access(10);
        }
        let ok = simulate_ping(&t, p1, Ipv4Addr::new(192, 168, 1, 20), None);
        assert!(ok.success, "в одном VLAN ping должен работать: {}", ok.message);
    }

    #[test]
    fn vlan_isolation_across_trunk() {
        let mut t = Topology::empty();
        let s1 = t.add_device(DevKind::Mes2408, (0.0, 0.0));
        let s2 = t.add_device(DevKind::Mes2408, (200.0, 0.0));
        let p1 = t.add_device(DevKind::Pc, (0.0, 120.0));
        let p2 = t.add_device(DevKind::Pc, (200.0, 120.0));
        t.connect(
            Endpoint { dev: s1, port: 0 },
            Endpoint { dev: p1, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: s2, port: 0 },
            Endpoint { dev: p2, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: s1, port: 1 },
            Endpoint { dev: s2, port: 1 },
            CableType::Crossover,
        )
        .unwrap();
        if let Some(d) = t.device_mut(s1) {
            d.ports[0].mode = PortMode::Access(10);
            d.ports[1].mode = PortMode::Trunk {
                native: 1,
                allowed: vec![10, 20],
            };
        }
        if let Some(d) = t.device_mut(s2) {
            d.ports[0].mode = PortMode::Access(20);
            d.ports[1].mode = PortMode::Trunk {
                native: 1,
                allowed: vec![10, 20],
            };
        }
        if let Some(d) = t.device_mut(p1) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 10), 24));
        }
        if let Some(d) = t.device_mut(p2) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 20), 24));
        }
        let r = simulate_ping(&t, p1, Ipv4Addr::new(192, 168, 1, 20), None);
        assert!(!r.success, "VLAN 10 и 20 через trunk не должны пересекаться: {}", r.message);
    }

    #[test]
    fn ping_in_same_lan() {        let (t, _r1, _s1, pc1) = lab();
        let r = simulate_ping(&t, pc1, Ipv4Addr::new(192, 168, 1, 1), None);
        assert!(r.success, "{}", r.message);
        assert!(r.path.len() >= 3);
    }

    #[test]
    fn ping_unknown_ip_fails() {
        let (t, _r1, _s1, pc1) = lab();
        let r = simulate_ping(&t, pc1, Ipv4Addr::new(10, 9, 9, 9), None);
        assert!(!r.success);
    }

    #[test]
    fn ospf_and_ipsec_path() {
        let mut t = Topology::empty();
        let r1 = t.add_device(DevKind::Esr100, (0.0, 0.0));
        let r2 = t.add_device(DevKind::Esr100, (300.0, 0.0));
        let pc = t.add_device(DevKind::Pc, (500.0, 0.0));
        t.connect(
            Endpoint { dev: r1, port: 1 },
            Endpoint { dev: r2, port: 0 },
            CableType::Crossover,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: r2, port: 1 },
            Endpoint { dev: pc, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        {
            let d = t.device_mut(r1).unwrap();
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 10, 1), 24));
            d.ports[1].ip = Some(Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 1), 30));
            d.ports[1].ospf_area = Some(0);
            d.ospf.enabled = true;
            d.ipsec.maps.push(CryptoMap {
                name: "CM".into(),
                seq: 10,
                peer: Ipv4Addr::new(10, 0, 0, 2),
                transform: "TS".into(),
                acl: None,
                psk: "secret".into(),
                enabled: true,
            });
            d.ports[1].crypto_map = Some("CM".into());
        }
        {
            let d = t.device_mut(r2).unwrap();
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 2), 30));
            d.ports[0].ospf_area = Some(0);
            d.ports[1].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 20, 1), 24));
            d.ospf.enabled = true;
            d.ipsec.maps.push(CryptoMap {
                name: "CM".into(),
                seq: 10,
                peer: Ipv4Addr::new(10, 0, 0, 1),
                transform: "TS".into(),
                acl: None,
                psk: "secret".into(),
                enabled: true,
            });
        }
        {
            let d = t.device_mut(pc).unwrap();
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 20, 10), 24));
            d.gateway = Some(Ipv4Addr::new(192, 168, 20, 1));
        }
        let r = simulate_ping(&t, r1, Ipv4Addr::new(192, 168, 20, 10), None);
        assert!(r.success, "{}", r.message);
        assert!(r.encrypted, "трафик должен быть зашифрован IPsec");
        assert!(r.path.contains(&r2));
    }

    #[test]
    fn gre_tunnel_carries_traffic() {
        let mut t = Topology::empty();
        let r1 = t.add_device(DevKind::Esr100, (0.0, 0.0));
        let r2 = t.add_device(DevKind::Esr100, (300.0, 0.0));
        let pc = t.add_device(DevKind::Pc, (500.0, 0.0));
        t.connect(
            Endpoint { dev: r1, port: 1 },
            Endpoint { dev: r2, port: 0 },
            CableType::Crossover,
        )
        .unwrap();
        t.connect(
            Endpoint { dev: r2, port: 1 },
            Endpoint { dev: pc, port: 0 },
            CableType::Straight,
        )
        .unwrap();
        {
            let d = t.device_mut(r1).unwrap();
            d.ports[1].ip = Some(Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 1), 30));
            d.tunnels.push(Tunnel {
                id: 1,
                mode: TunnelMode::Gre,
                source: Some(Ipv4Addr::new(10, 0, 0, 1)),
                dest: Some(Ipv4Addr::new(10, 0, 0, 2)),
                ip: Some(Ipv4Net::new(Ipv4Addr::new(172, 16, 0, 1), 30)),
                enabled: true,
                keepalive: false,
            });
            d.routes.push(Route::static_route(
                Ipv4Net::new(Ipv4Addr::new(192, 168, 30, 0), 24),
                None,
                Some("tunnel1".to_string()),
            ));
        }
        {
            let d = t.device_mut(r2).unwrap();
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 2), 30));
            d.ports[1].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 30, 1), 24));
            d.tunnels.push(Tunnel {
                id: 1,
                mode: TunnelMode::Gre,
                source: Some(Ipv4Addr::new(10, 0, 0, 2)),
                dest: Some(Ipv4Addr::new(10, 0, 0, 1)),
                ip: Some(Ipv4Net::new(Ipv4Addr::new(172, 16, 0, 2), 30)),
                enabled: true,
                keepalive: false,
            });
        }
        {
            let d = t.device_mut(pc).unwrap();
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 30, 10), 24));
            d.gateway = Some(Ipv4Addr::new(192, 168, 30, 1));
        }
        let r = simulate_ping(&t, r1, Ipv4Addr::new(192, 168, 30, 10), None);
        assert!(r.success, "{}", r.message);
        assert!(r.tunnel, "маршрут должен идти через GRE-туннель");
    }

    #[test]
    fn sip_call_between_phones() {
        use crate::model::{DevKind, VoipCfg};
        let mut t = Topology::empty();
        let sw = t.add_device(DevKind::Mes2408, (0.0, 0.0));
        let pbx = t.add_device(DevKind::Pbx, (200.0, 0.0));
        let p1 = t.add_device(DevKind::IpPhone, (0.0, 150.0));
        let p2 = t.add_device(DevKind::IpPhone, (0.0, 250.0));
        for (port, dev) in [(0usize, pbx), (1, p1), (2, p2)] {
            t.connect(
                Endpoint { dev: sw, port },
                Endpoint { dev, port: 0 },
                CableType::Straight,
            )
            .unwrap();
        }
        if let Some(d) = t.device_mut(pbx) {
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(192, 168, 20, 5), 24));
        }
        for (id, num, ip) in [
            (p1, "101", Ipv4Addr::new(192, 168, 20, 11)),
            (p2, "102", Ipv4Addr::new(192, 168, 20, 12)),
        ] {
            if let Some(d) = t.device_mut(id) {
                d.ports[0].ip = Some(Ipv4Net::new(ip, 24));
                d.voip = VoipCfg {
                    protocol: "sip".into(),
                    number: num.into(),
                    registrar: Some(Ipv4Addr::new(192, 168, 20, 5)),
                    codec: "g711".into(),
                    registered: true,
                    auto_answer: false,
                };
            }
        }
        let r = simulate_call(&t, p1, "102");
        assert!(r.success, "{}", r.message);
        assert_eq!(r.protocol, "sip");
        assert!(r.path.contains(&pbx));
        assert!(!simulate_call(&t, p1, "999").success);
    }

    #[test]
    fn acl_denies_icmp() {        let mut t = Topology::empty();
        let r1 = t.add_device(DevKind::Esr100, (0.0, 0.0));
        let r2 = t.add_device(DevKind::Esr100, (300.0, 0.0));
        t.connect(
            Endpoint { dev: r1, port: 1 },
            Endpoint { dev: r2, port: 0 },
            CableType::Crossover,
        )
        .unwrap();
        {
            let d = t.device_mut(r1).unwrap();
            d.ports[1].ip = Some(Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 1), 30));
            d.routes.push(Route::static_route(
                Ipv4Net::new(Ipv4Addr::new(10, 9, 9, 0), 24),
                Some(Ipv4Addr::new(10, 0, 0, 2)),
                None,
            ));
            let mut acl = Acl::new("DENY_ICMP", AclKind::Extended);
            acl.rules.push(AclRule {
                action: AclAction::Deny,
                proto: "icmp".to_string(),
                src: None,
                dst: None,
                dst_port: None,
            });
            d.acls.push(acl);
            d.ports[1].acl_out = Some("DENY_ICMP".to_string());
        }
        {
            let d = t.device_mut(r2).unwrap();
            d.ports[0].ip = Some(Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 2), 30));
            d.ports[1].ip = Some(Ipv4Net::new(Ipv4Addr::new(10, 9, 9, 1), 30));
        }
        let r = simulate_ping(&t, r1, Ipv4Addr::new(10, 9, 9, 1), None);
        assert!(!r.success);
        assert!(r.message.contains("ACL"), "{}", r.message);
    }
}

