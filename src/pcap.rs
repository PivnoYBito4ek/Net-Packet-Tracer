//! Минимальный генератор pcap-файлов с синтетическими ICMP-пакетами.
//! Файл открывается в Wireshark; пакеты отражают путь и параметры PDU NTS.

use std::io::{self, Write};
use std::net::Ipv4Addr;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Packet {
    pub src_mac: [u8; 6],
    pub dst_mac: [u8; 6],
    pub src_ip: Ipv4Addr,
    pub dst_ip: Ipv4Addr,
    pub ttl: u8,
    pub icmp_id: u16,
    pub icmp_seq: u16,
}

fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut i = 0;
    while i + 1 < data.len() {
        sum += u16::from_be_bytes([data[i], data[i + 1]]) as u32;
        i += 2;
    }
    if i < data.len() {
        sum += (data[i] as u32) << 8;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

fn ethernet(p: &Packet) -> Vec<u8> {
    let mut f = Vec::with_capacity(14 + 20 + 20 + 24);
    f.extend_from_slice(&p.dst_mac);
    f.extend_from_slice(&p.src_mac);
    f.extend_from_slice(&[0x08, 0x00]);

    let mut icmp = vec![8u8, 0, 0, 0];
    icmp.extend_from_slice(&p.icmp_id.to_be_bytes());
    icmp.extend_from_slice(&p.icmp_seq.to_be_bytes());
    icmp.extend_from_slice(b"NTS-PDU-PACKET");
    let c = checksum(&icmp);
    icmp[2..4].copy_from_slice(&c.to_be_bytes());

    let total = 20 + icmp.len() as u16;
    let mut ip = vec![0u8; 20];
    ip[0] = 0x45;
    ip[1] = 0;
    ip[2..4].copy_from_slice(&total.to_be_bytes());
    ip[4..6].copy_from_slice(&1u16.to_be_bytes());
    ip[6..8].copy_from_slice(&0x4000u16.to_be_bytes());
    ip[8] = p.ttl;
    ip[9] = 1; // ICMP
    ip[12..16].copy_from_slice(&p.src_ip.octets());
    ip[16..20].copy_from_slice(&p.dst_ip.octets());
    let c = checksum(&ip);
    ip[10..12].copy_from_slice(&c.to_be_bytes());

    f.extend_from_slice(&ip);
    f.extend_from_slice(&icmp);
    f
}

pub fn write(path: &std::path::Path, packets: &[Packet]) -> io::Result<()> {
    let mut f = std::fs::File::create(path)?;
    f.write_all(&0xA1B2C3D4u32.to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&4u16.to_le_bytes())?;
    f.write_all(&0i32.to_le_bytes())?;
    f.write_all(&0u32.to_le_bytes())?;
    f.write_all(&65535u32.to_le_bytes())?;
    f.write_all(&1u32.to_le_bytes())?; // LINKTYPE_ETHERNET

    let base = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    for (i, p) in packets.iter().enumerate() {
        let frame = ethernet(p);
        let len = frame.len() as u32;
        f.write_all(&(base as u32 + i as u32).to_le_bytes())?;
        f.write_all(&(i as u32 * 1000).to_le_bytes())?;
        f.write_all(&len.to_le_bytes())?;
        f.write_all(&len.to_le_bytes())?;
        f.write_all(&frame)?;
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_valid_pcap_header_and_packet() {
        let p = Packet {
            src_mac: [2, 0, 0, 0, 1, 1],
            dst_mac: [2, 0, 0, 0, 1, 2],
            src_ip: Ipv4Addr::new(10, 0, 0, 1),
            dst_ip: Ipv4Addr::new(10, 0, 0, 2),
            ttl: 64,
            icmp_id: 1,
            icmp_seq: 1,
        };
        let path = std::env::current_dir().unwrap().join("target").join("nts_test_pcap.pcap");
        write(&path, &[p]).unwrap();
        let data = std::fs::read(&path).unwrap();
        assert!(data.len() > 24);
        assert_eq!(&data[0..4], &0xA1B2C3D4u32.to_le_bytes());
        assert_eq!(&data[20..24], &1u32.to_le_bytes());
        let _ = std::fs::remove_file(path);
    }
}
