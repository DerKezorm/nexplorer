//! Ein schlafendes Gerät im eigenen Netz aufwecken („Wake on LAN“).
//!
//! Dafür braucht es die Hardware-Adresse (MAC). Der Kernel kennt sie, solange man mit dem Gerät spricht: Nach dem
//! Verbinden steht sie in `/proc/net/arp`, und nexplorer merkt sie sich zum Netzlaufwerk. Geweckt wird nur auf Wunsch.

use std::ffi::CStr;
use std::io;
use std::net::{Ipv4Addr, UdpSocket};

/// Die Hardware-Adresse zu `ip` aus dem Text von `/proc/net/arp`; nur im eigenen Netz bekannt
pub fn mac_aus_arp(text: &str, ip: Ipv4Addr) -> Option<String> {
    // IP address  HW type  Flags  HW address  Mask  Device
    text.lines().skip(1).find_map(|z| {
        let f: Vec<&str> = z.split_whitespace().collect();
        let mac = f.get(3)?;
        let fertig = u32::from_str_radix(f[2].trim_start_matches("0x"), 16).is_ok_and(|f| f & 2 != 0);
        (f[0].parse() == Ok(ip) && fertig && lesen(mac).is_some_and(|m| m != [0; 6])).then(|| mac.to_lowercase())
    })
}

fn lesen(mac: &str) -> Option<[u8; 6]> {
    let teile: Vec<u8> = mac.split(':').map(|t| u8::from_str_radix(t, 16).ok()).collect::<Option<_>>()?;
    teile.try_into().ok()
}

/// Das „Magic Packet“: sechsmal FF, dann sechzehnmal die Adresse
fn paket(mac: &str) -> Option<Vec<u8>> {
    let m = lesen(mac)?;
    Some([0xff; 6].into_iter().chain(m.iter().copied().cycle().take(16 * 6)).collect())
}

/// Die Rundruf-Adressen aller Netze, in denen dieser Rechner steckt
fn rundrufe() -> Vec<Ipv4Addr> {
    let mut aus = Vec::new();
    // SAFETY: getifaddrs füllt eine Liste, die bis freeifaddrs gilt; gelesen werden nur Einträge mit IPv4-Adresse
    unsafe {
        let mut liste: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut liste) != 0 {
            return aus;
        }
        let mut i = liste;
        while let Some(e) = i.as_ref() {
            i = e.ifa_next;
            let art = (libc::IFF_UP | libc::IFF_BROADCAST) as u32;
            if e.ifa_flags & art != art || e.ifa_addr.is_null() || e.ifa_ifu.is_null() {
                continue;
            }
            // Container und virtuelle Maschinen auf diesem Rechner
            let name = CStr::from_ptr(e.ifa_name).to_bytes();
            if [&b"docker"[..], b"br-", b"veth", b"virbr"].iter().any(|v| name.starts_with(v)) {
                continue;
            }
            if i32::from((*e.ifa_addr).sa_family) == libc::AF_INET {
                let a = &*(e.ifa_ifu as *const libc::sockaddr_in);
                aus.push(Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr)));
            }
        }
        libc::freeifaddrs(liste);
    }
    aus.sort_unstable();
    aus.dedup();
    aus
}

/// Schickt den Weckruf in alle Netze dieses Rechners
pub fn rufen(mac: &str) -> io::Result<()> {
    let paket = paket(mac).ok_or(io::ErrorKind::InvalidInput)?;
    let dose = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    dose.set_broadcast(true)?;
    let mut ergebnis = Err(io::ErrorKind::NetworkUnreachable.into());
    for ziel in rundrufe().into_iter().chain([Ipv4Addr::BROADCAST]) {
        match dose.send_to(&paket, (ziel, 9)) {
            Ok(_) => ergebnis = Ok(()),
            Err(e) if ergebnis.is_err() => ergebnis = Err(e),
            Err(_) => {}
        }
    }
    ergebnis
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARP: &str = "IP address       HW type     Flags       HW address            Mask     Device\n\
        192.168.1.10     0x1         0x2         00:11:32:AA:bb:0c     *        eth0\n\
        192.168.1.11     0x1         0x0         00:00:00:00:00:00     *        eth0\n\
        192.168.1.1      0x1         0x2         02:00:00:00:00:01     *        eth0\n";

    #[test]
    fn adresse_aus_der_tabelle_des_kernels() {
        let mac = |ip: [u8; 4]| mac_aus_arp(ARP, ip.into());
        assert_eq!(mac([192, 168, 1, 10]).as_deref(), Some("00:11:32:aa:bb:0c"));
        assert_eq!(mac([192, 168, 1, 1]).as_deref(), Some("02:00:00:00:00:01"));
        assert_eq!((mac([192, 168, 1, 11]), mac([192, 168, 1, 100])), (None, None));
        assert_eq!(mac_aus_arp("", Ipv4Addr::LOCALHOST), None);
    }

    #[test]
    fn das_paket_hat_die_adresse_sechzehnmal() {
        let p = paket("00:11:32:aa:bb:0c").unwrap();
        assert_eq!((p.len(), &p[..6]), (102, &[0xff; 6][..]));
        assert!(p[6..].chunks(6).all(|m| m == [0, 0x11, 0x32, 0xaa, 0xbb, 0x0c]));
        assert_eq!((paket("00:11:32"), paket("quatsch")), (None, None));
    }
}
