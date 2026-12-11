Name:           nts
Version:        1.3.1
Release:        1%{?dist}
Summary:        Net Packet Tracer (NTS) — симулятор сетей с открытым кодом

License:        GPL-3.0-or-later
URL:            https://github.com/PivnoYBito4ek/Net-Packet-Tracer
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  pkgconf
BuildRequires:  gtk3-devel
BuildRequires:  libxkbcommon-devel
BuildRequires:  mesa-libGL-devel
BuildRequires:  mesa-libEGL-devel
BuildRequires:  wayland-devel
BuildRequires:  libXcursor-devel
BuildRequires:  libXrandr-devel
BuildRequires:  libXi-devel

Requires:       gtk3
Requires:       mesa-libGL
Requires:       mesa-libEGL
Requires:       libxkbcommon
Requires:       wayland

%description
Альтернатива Cisco Packet Tracer с открытым кодом: топология,
VLAN, маршрутизация (OSPF/RIP), ACL/IPsec, телефония, IoT, Wi-Fi
и Media Bridge. Проект развивается и пока не является полной заменой.

%prep
%autosetup -n Net-Packet-Tracer-%{version}

%build
cargo build --release --locked

%install
install -Dm0755 target/release/NTS %{buildroot}%{_bindir}/nts
install -Dm0644 packaging/nts.desktop %{buildroot}%{_datadir}/applications/nts.desktop
install -Dm0644 assets/icon.png %{buildroot}%{_datadir}/icons/hicolor/512x512/apps/nts.png

%files
%license LICENSE
%doc README.md
%{_bindir}/nts
%{_datadir}/applications/nts.desktop
%{_datadir}/icons/hicolor/512x512/apps/nts.png

%changelog
* Fri Dec 11 2026 Net Packet Tracer Contributors <contributors@netpackettracer.local> - 1.3.1-1
- Исправлены подписи в выборе интерфейсов; ручная постановка устройств кликом

* Fri Dec 11 2026 Net Packet Tracer Contributors <contributors@netpackettracer.local> - 1.3.0-1
- NAT PAT, Media Bridge на Wi-Fi Router, диалог выбора интерфейсов; удалён IPTV

* Fri Dec 11 2026 Net Packet Tracer Contributors <contributors@netpackettracer.local> - 1.2.0-1
- Initial Fedora package template
