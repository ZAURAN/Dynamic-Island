//! Сеть: a 3 s peek when Wi-Fi connects or drops, the internet goes or comes back, a VPN switches on or off.
//! A thread sleeps until Windows reports a network change, waits until it settles, reads the state and posts it.
//! Read-only. The Wi-Fi name is the profile name: asking for the SSID itself needs the location permission.

use super::battery::{draw_hud, show_hud, Hud, BLUE};
use super::{Feature, FeatureCtx, Kind, PeekPayload};
use crate::app::log;
use crate::app::ui_thread::Poster;
use crate::ui::render::{Draw, Rect};
use crate::ui::widgets::{GREEN, ORANGE};
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation, NetworkStatusChangedEventHandler};
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, GetAdaptersAddresses, NotifyUnicastIpAddressChange, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
    IP_ADAPTER_ADDRESSES_LH, MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::AF_UNSPEC;

const PEEK_KEY: &str = "network";
const SHOW_FOR: Duration = Duration::from_secs(3);
/// No news until the network has been quiet this long: roaming, waking up and VPN handshakes flicker.
const SETTLE: Duration = Duration::from_secs(2);
const ICON_WIFI: &str = "\u{E701}";
const ICON_GLOBE: &str = "\u{E774}";
const ICON_VPN: &str = "\u{E705}";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Net {
    /// Name of the connected Wi-Fi network.
    pub wifi: Option<String>,
    pub online: bool,
    /// Name of the VPN adapter that is up.
    pub vpn: Option<String>,
}

/// The one thing worth saying about `was` → `now`; Wi-Fi first: a lost Wi-Fi takes the internet and the VPN with it.
fn news(was: &Net, now: &Net) -> Option<Hud> {
    let hud = |glyph, accent, title: String, sub: &str| Some(Hud { glyph, accent, title, subtitle: Some(sub.into()) });
    if was.wifi != now.wifi {
        return match &now.wifi {
            Some(name) if now.online => hud(ICON_WIFI, BLUE, name.clone(), "Wi-Fi подключён"),
            Some(name) => hud(ICON_WIFI, ORANGE, name.clone(), "Wi-Fi подключён, интернета пока нет"),
            None if now.online => hud(ICON_WIFI, BLUE, "Wi-Fi отключён".into(), "Интернет идёт по другой сети"),
            None => hud(ICON_WIFI, ORANGE, "Wi-Fi отключён".into(), "Нет интернета"),
        };
    }
    if was.online != now.online {
        return match (&now.wifi, now.online) {
            (_, true) => hud(ICON_GLOBE, GREEN, "Интернет снова есть".into(), now.wifi.as_deref().unwrap_or("Подключение восстановлено")),
            (Some(name), false) => hud(ICON_GLOBE, ORANGE, "Нет интернета".into(), &format!("Wi-Fi «{name}» подключён")),
            (None, false) => hud(ICON_GLOBE, ORANGE, "Нет интернета".into(), "Проверьте подключение к сети"),
        };
    }
    match (&was.vpn, &now.vpn) {
        (None, Some(name)) => hud(ICON_VPN, GREEN, "VPN включён".into(), name),
        (Some(name), None) => hud(ICON_VPN, ORANGE, "VPN выключен".into(), name),
        _ => None,
    }
}

/// PPP (the Windows VPN client) and virtual tunnels (WireGuard, Wintun: most VPN apps), or a known driver that
/// pretends to be Ethernet.
// ponytail: a VPN with an Ethernet-like driver of another name stays unseen; add its name here
fn is_vpn(if_type: u32, description: &str) -> bool {
    const DRIVERS: [&str; 4] = ["vpn", "tap-windows", "wireguard", "anyconnect"];
    let d = description.to_lowercase();
    matches!(if_type, 23 | 53) || DRIVERS.iter().any(|n| d.contains(n))
}

/// Friendly name of the first VPN adapter that is up.
fn vpn() -> Option<String> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 * 1024u32;
    for _ in 0..3 {
        // u64: IP_ADAPTER_ADDRESSES_LH is 8-byte aligned
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let first = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        let err = unsafe { GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(first), &mut size) };
        if err == ERROR_BUFFER_OVERFLOW.0 {
            continue; // `size` is now what it needs
        }
        if err != ERROR_SUCCESS.0 {
            return None;
        }
        let mut next = first as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = unsafe { next.as_ref() } {
            let text = |s: windows::core::PWSTR| if s.is_null() { String::new() } else { unsafe { s.to_string() }.unwrap_or_default() };
            if a.OperStatus == IfOperStatusUp && is_vpn(a.IfType, &text(a.Description)) {
                return Some(text(a.FriendlyName));
            }
            next = a.Next;
        }
        return None;
    }
    None
}

fn read() -> Net {
    let online = NetworkInformation::GetInternetConnectionProfile().and_then(|p| p.GetNetworkConnectivityLevel()).is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess);
    let wifi = NetworkInformation::GetConnectionProfiles().ok().and_then(|all| {
        all.into_iter()
            .find(|p| p.IsWlanConnectionProfile().unwrap_or(false) && p.GetNetworkConnectivityLevel().is_ok_and(|l| l != NetworkConnectivityLevel::None))
            .and_then(|p| p.ProfileName().ok())
            .map(|n| n.to_string())
    });
    Net { wifi, online, vpn: vpn() }
}

/// Windows' two change signals, both feeding one worker thread; dropping it ends the thread (its channel closes).
struct Watcher {
    /// `NetworkStatusChanged`: the internet and Wi-Fi.
    status: Option<i64>,
    /// `NotifyUnicastIpAddressChange`: a VPN tunnel may come and go without a status change.
    address: HANDLE,
    /// The address callback's context; freed after the callback is cancelled.
    _signal: Box<Sender<()>>,
}

impl Watcher {
    fn start(poster: Poster) -> Self {
        let (tx, rx) = channel::<()>();
        _ = std::thread::Builder::new().name("network".into()).spawn(move || work(rx, poster));
        let status_tx = tx.clone();
        let handler = NetworkStatusChangedEventHandler::new(move |_| {
            _ = status_tx.send(());
            Ok(())
        });
        let status = NetworkInformation::NetworkStatusChanged(&handler).inspect_err(|e| log::warn(format!("network watcher: {e}"))).ok();
        let signal = Box::new(tx);
        let mut address = HANDLE::default();
        let err = unsafe { NotifyUnicastIpAddressChange(AF_UNSPEC, Some(on_address), Some(&*signal as *const Sender<()> as *const c_void), false, &mut address) };
        if err != ERROR_SUCCESS {
            log::warn(format!("network watcher: address notifications failed ({})", err.0));
            address = HANDLE::default();
        }
        Self { status, address, _signal: signal }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        if let Some(token) = self.status {
            _ = NetworkInformation::RemoveNetworkStatusChanged(token);
        }
        if !self.address.is_invalid() {
            // returns after a running callback has finished
            unsafe { _ = CancelMibChangeNotify2(self.address) };
        }
    }
}

unsafe extern "system" fn on_address(context: *const c_void, _row: *const MIB_UNICASTIPADDRESS_ROW, _kind: MIB_NOTIFICATION_TYPE) {
    _ = unsafe { &*(context as *const Sender<()>) }.send(());
}

/// The first state is a silent baseline; then one read per settled burst of changes.
fn work(rx: Receiver<()>, poster: Poster) {
    let mut last = read();
    while rx.recv().is_ok() {
        loop {
            match rx.recv_timeout(SETTLE) {
                Ok(()) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let now = read();
        if let Some(hud) = news(&last, &now) {
            poster.post_feature::<NetworkFeature>(move |f, _| f.on_news(hud));
        }
        last = now;
    }
}

pub struct NetworkFeature {
    ctx: FeatureCtx,
    watcher: Option<Watcher>,
}

impl NetworkFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), watcher: None }
    }

    fn on_news(&mut self, hud: Hud) {
        if self.watcher.is_some() {
            log::info("network changed"); // no names in the log
            show_hud(&self.ctx, Kind::Network, PEEK_KEY, SHOW_FOR, false, 45, hud);
        }
    }
}

impl Feature for NetworkFeature {
    fn kind(&self) -> Kind {
        Kind::Network
    }

    fn title(&self) -> &'static str {
        "Сеть"
    }

    fn glyph(&self) -> &'static str {
        ICON_WIFI
    }

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, payload: &PeekPayload) {
        draw_hud(d, r, payload);
    }

    fn start(&mut self, ctx: &FeatureCtx) {
        self.watcher = Some(Watcher::start(ctx.poster()));
    }

    fn stop(&mut self, ctx: &FeatureCtx) {
        self.watcher = None;
        ctx.hub().dismiss_peek(PEEK_KEY);
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        let net = |wifi: Option<&str>, online, vpn: Option<&str>| Net { wifi: wifi.map(Into::into), online, vpn: vpn.map(Into::into) };
        let (was, now) = match scenario {
            "network" => (net(None, false, None), net(Some("Home 5G"), true, None)),
            "network-off" => (net(Some("Home 5G"), true, None), net(Some("Home 5G"), false, None)),
            "network-vpn" => (net(Some("Home 5G"), true, None), net(Some("Home 5G"), true, Some("NordLynx"))),
            _ => return,
        };
        if let Some(hud) = news(&was, &now) {
            show_hud(ctx, Kind::Network, PEEK_KEY, Duration::ZERO, true, 45, hud);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(wifi: &str, online: bool, vpn: &str) -> Net {
        let some = |s: &str| (!s.is_empty()).then(|| s.to_string());
        Net { wifi: some(wifi), online, vpn: some(vpn) }
    }

    fn said(was: Net, now: Net) -> Option<(String, String)> {
        news(&was, &now).map(|h| (h.title, h.subtitle.unwrap()))
    }

    #[test]
    fn says_one_thing_per_change_and_nothing_without_one() {
        let s = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(said(net("Home", true, ""), net("Home", true, "")), None);
        assert_eq!(said(net("", false, ""), net("Home", true, "")), s("Home", "Wi-Fi подключён"));
        assert_eq!(said(net("Home", true, ""), net("Cafe", false, "")), s("Cafe", "Wi-Fi подключён, интернета пока нет"));
        assert_eq!(said(net("Home", true, "Nord"), net("", false, "")), s("Wi-Fi отключён", "Нет интернета"), "not three peeks");
        assert_eq!(said(net("Home", true, ""), net("", true, "")), s("Wi-Fi отключён", "Интернет идёт по другой сети"), "a cable took over");
        assert_eq!(said(net("Home", true, ""), net("Home", false, "")), s("Нет интернета", "Wi-Fi «Home» подключён"));
        assert_eq!(said(net("", true, ""), net("", false, "")), s("Нет интернета", "Проверьте подключение к сети"));
        assert_eq!(said(net("", false, ""), net("", true, "")), s("Интернет снова есть", "Подключение восстановлено"));
        assert_eq!(said(net("Home", true, ""), net("Home", true, "NordLynx")), s("VPN включён", "NordLynx"));
        assert_eq!(said(net("Home", true, "NordLynx"), net("Home", true, "")), s("VPN выключен", "NordLynx"));
    }

    #[test]
    fn a_vpn_is_told_from_ordinary_and_virtual_machine_adapters() {
        assert!(is_vpn(53, "NordLynx Tunnel") && is_vpn(23, "WAN Miniport (IKEv2)") && is_vpn(6, "TAP-Windows Adapter V9"));
        assert!(!is_vpn(6, "Realtek PCIe GbE Family Controller") && !is_vpn(71, "Intel(R) Wi-Fi 6 AX201 160MHz"));
        assert!(!is_vpn(6, "Hyper-V Virtual Ethernet Adapter") && !is_vpn(6, "VirtualBox Host-Only Ethernet Adapter"));
    }

    #[test]
    fn the_watcher_starts_and_stops() {
        let (poster, _rx) = Poster::channel();
        let w = Watcher::start(poster);
        assert!(w.status.is_some() && !w.address.is_invalid());
        drop(w);
    }
}
