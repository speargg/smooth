//! Quick settings: what the status island grows into.
use super::bar::{battery_color, battery_glyph, device_color, device_glyph, net_glyph, percent, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Theme, Tile};
use smooth_core::i18n::{pair, tr};
use smooth_core::{rect, Rect};
use smooth_platform::drives::Drive;
use smooth_platform::net::{Bluetooth, Wifi};
use smooth_platform::power::Mode;
use smooth_platform::vpn;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 16.0;
const TRAY_COLS: usize = 8;
/// Where Windows has its Bluetooth devices, and pairs new ones.
const DEVICES: &str = "ms-settings:bluetooth";

/// The icons in the quick settings themselves.
fn tray(st: &State) -> Vec<usize> {
    if st.cfg.bar.tray_arrow {
        vec![]
    } else {
        st.tray_icons()
    }
}
/// All that can be pinned, and last those that are hidden.
fn every_tray(st: &State) -> Vec<usize> {
    let hidden = |i: &usize| st.tray[*i].available() && st.cfg.bar.tray_hidden.contains(&st.tray[*i].pin_key);
    st.tray_icons().into_iter().chain((0..st.tray.len()).filter(hidden)).collect()
}

fn tray_label(st: &State, i: usize) -> String {
    let tip = &st.tray[i].tip;
    if tip.is_empty() {
        tr("App in the background").to_string()
    } else {
        tip.replace(['\r', '\n'], " ")
    }
}

pub(super) fn toggle_pin(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_pin(&key)))
}

pub(super) fn toggle_hidden(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_hidden(&key)))
}

pub(super) fn tray_icon(ui: &mut Ui, i: usize, q: Rect) {
    let (tip, key) = (tray_label(ui.st, i), ui.st.tray[i].pin_key.clone());
    if ui.st.tray_drag.as_ref().is_some_and(|d| d.key == key) {
        // It hangs on the pointer, and this is where it would go.
        ui.p.fill(q.center(26.0, 26.0), 9.0, ui.c.track);
    } else {
        ui.picture(&IconRef::File(format!("tray:{i}")), q.center(16.0, 16.0));
    }
    let s = ui.spot(q, &tip, 11.0, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    s.drag = Some(key);
}
fn tray_rows(ui: &mut Ui, a: &mut Rect, icons: &[usize], cols: usize) {
    for row in icons.chunks(cols) {
        for (i, r) in row.iter().zip(a.cut_top(42.0).columns(cols, 0.0)) {
            tray_icon(ui, *i, r.center(38.0, 38.0));
        }
    }
}
/// How many of `n` stand next to each other behind the arrow: one row, or a block that is wider than high with as few gaps as can be.
fn across(n: usize) -> usize {
    if n <= 5 {
        return n.max(1);
    }
    (3..=6usize).filter(|c| (2..*c).contains(&n.div_ceil(*c))).min_by_key(|c| (n.next_multiple_of(*c) - n, n.div_ceil(*c))).unwrap_or(6)
}
#[test]
fn icons_behind_the_arrow_take_no_more_room_than_they_need() {
    let shape = |n: usize| (across(n), n.div_ceil(across(n)));
    assert_eq!([0, 1, 5, 6, 7, 11, 16, 20, 40].map(shape), [(1, 0), (1, 1), (5, 1), (3, 2), (4, 2), (6, 2), (6, 3), (5, 4), (6, 7)]);
    assert!((6..25).all(|n| n % across(n) != 1), "none is alone in the last row");
}
pub fn tray_size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = super::bar::other_tray(st, ctx).len().max(1);
    (across(n) as f32 * 42.0 + 14.0, n.div_ceil(across(n)) as f32 * 42.0 + 14.0)
}
pub fn tray_panel(ui: &mut Ui) {
    let icons = super::bar::other_tray(ui.st, ui.ctx);
    let mut a = ui.p.area().inset(7.0, 7.0);
    tray_rows(ui, &mut a, &icons, across(icons.len()));
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    let all = || st.screens.first().filter(|_| st.cfg.quick.all_screens);
    st.screens.iter().find(|s| s.monitor == ctx.monitor).or_else(all)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
    // Unless it is there for all of them.
    st.screens.pop();
    st.cfg.quick.all_screens = true;
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.5);
}

#[test]
fn one_click_does_not_cut_the_connection() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
    let mut st = State::new(Default::default(), look);
    let net = |ssid: &str, connected| Wifi { ssid: ssid.into(), secure: true, known: connected, connected, ..Default::default() };
    let (home, other) = (net("home", true), net("other", false));
    assert!(matches!(click(&st, &home), Some(Act::Network(s)) if s == "home"));
    assert!(matches!(click(&st, &other), Some(Act::Connect(s, true)) if s == "other"));
    st.wifi_open = Some("home".into());
    assert!(opened(&st, &home) && !opened(&st, &other));
    st.net.joining = Some("other".into());
    assert!(click(&st, &other).is_none());

    // A password is hidden until somebody wants to see it, and nothing else ever is.
    assert!(st.masked(Field::WifiPassword) && !st.masked(Field::Search));
    st.wifi_show = true;
    assert!(!st.masked(Field::WifiPassword));

    // One that could not be joined can be forgotten, if there is something to forget.
    (st.net.joining, st.net.failed) = (None, Some("other".into()));
    assert!(!opened(&st, &other));
    let saved = Wifi { known: true, ..other };
    assert!(opened(&st, &saved));
    st.net.joining = Some("other".into());
    assert!(!opened(&st, &saved));
}

/// How tiles look and what they are called.
pub fn tile(t: Tile) -> (char, &'static str) {
    match t {
        Tile::Network => (g::WIFI[4], tr("Network")),
        Tile::Bluetooth => (g::BLUETOOTH, "Bluetooth"),
        Tile::Sound => (g::SPEAKER, tr("Sound")),
        Tile::Power => (g::SPEED, tr("Power")),
        Tile::Vpn => (g::VPN, "VPN"),
        Tile::Quiet => (g::BELL, tr("Do not disturb")),
        Tile::Focus => (g::FOCUS, tr("Focus")),
        Tile::Theme => (g::BRUSH, tr("Theme")),
        Tile::Screenshot => (g::PICTURE, tr("Screenshot")),
        Tile::ColourPicker => (g::PICKER, tr("Colour picker")),
        Tile::NightLight => (g::NIGHT, tr("Night light")),
        Tile::DarkMode => (g::CONTRAST, tr("Dark mode")),
        Tile::Airplane => (g::AIRPLANE, tr("Airplane mode")),
        Tile::Hotspot => (g::HOTSPOT, tr("Hotspot")),
        Tile::BatterySaver => (g::LEAF, tr("Battery saver")),
        Tile::Microphones => (g::MIC_OFF, tr("Mute microphones")),
        Tile::Cast => (g::CAST, tr("Cast")),
        Tile::Project => (g::SCREEN, tr("Project")),
        Tile::Accessibility => (g::ACCESS, tr("Accessibility")),
    }
}
/// Where a right click leads: to the page Windows has for it, or else to the list of tiles.
fn page(t: Tile) -> Act {
    let page = match t {
        Tile::Network => "ms-settings:network",
        Tile::Bluetooth => DEVICES,
        Tile::Sound | Tile::Microphones => "ms-settings:sound",
        Tile::Power => "ms-settings:powersleep",
        Tile::Vpn => vpn::PAGE,
        Tile::NightLight => "ms-settings:nightlight",
        Tile::DarkMode => "ms-settings:personalization-colors",
        Tile::Airplane => smooth_platform::net::AIRPLANE_PAGE,
        Tile::Hotspot => smooth_platform::hotspot::PAGE,
        Tile::BatterySaver => "ms-settings:batterysaver",
        Tile::Project => "ms-settings:display",
        Tile::Accessibility => "ms-settings:easeofaccess",
        _ => return Act::Open(What::Settings(Page::Quick)),
    };
    Act::Url(page.into())
}
/// Whether this computer has any use for it.
pub fn useful(st: &State, t: Tile) -> bool {
    t != Tile::BatterySaver || st.battery.is_some()
}
/// Those of one kind that are shown, in their order.
fn tiles(st: &State, wide: bool) -> Vec<Tile> {
    st.cfg.quick.tiles.iter().copied().filter(|t| t.wide() == wide && useful(st, *t)).collect()
}
const WIDE: (usize, f32) = (2, 62.0);
const SMALL: (usize, f32) = (4, 66.0);
/// What so many tiles take up, with the gap below them.
fn tiles_height(n: usize, (cols, h): (usize, f32)) -> f32 {
    match n.div_ceil(cols) {
        0 => 0.0,
        rows => rows as f32 * (h + 8.0) + 4.0,
    }
}
fn small_height(st: &State) -> f32 {
    let h = tiles_height(tiles(st, false).len(), SMALL);
    // The mixer takes their place, and has to fit into it.
    if st.mixer {
        h.max(tiles_height(8, SMALL))
    } else {
        h
    }
}

/// The drives that can be pulled out. With more of them there would be no room for the rest.
fn drives(st: &State) -> &[Drive] {
    let n = if st.cfg.quick.drives { st.drives.len().min(4) } else { 0 };
    &st.drives[..n]
}
fn drives_height(st: &State) -> f32 {
    drives(st).len() as f32 * 54.0
}
/// The icons in the background, and the last row.
fn foot_height(st: &State) -> f32 {
    match tray(st).len().div_ceil(TRAY_COLS) {
        0 => 36.0,
        rows => 28.0 + rows as f32 * 42.0 + 8.0 + 36.0,
    }
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    if let Some(h) = popup_height(st, q) {
        let width = if q == Quick::Charge(None) { (st.receivers.len().max(2) as f32 * 152. + 24.).min(ctx.w - 24.) } else { 328. };
        return (width, (h + 24.).min(ctx.h - 24.));
    }
    let h = match q {
        Quick::Mix | Quick::Swap | Quick::Charge(_) => unreachable!(),
        Quick::Main => {
            let sliders = 1.0 + brightness(st, ctx).is_some() as u8 as f32;
            PAD * 2.0 + tiles_height(tiles(st, true).len(), WIDE) + sliders * 48.0 + small_height(st) + drives_height(st) + foot_height(st)
        }
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Vpn => (PAD * 2.0 + 48.0 + (st.net.vpns.len() as f32 * 48.0).max(150.0) + 46.0).min(440.0),
        Quick::Tray => (PAD * 2.0 + 48.0 + every_tray(st).len().max(1) as f32 * 46.0).min(500.0),
        Quick::Sound => (PAD * 2.0 + 48.0 + 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + session_height(st)).min(620.0),
        Quick::Power => {
            let above = if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 };
            PAD * 2.0 + 48.0 + above + 28.0 + (st.plans.len() as f32 * 42.0).min(260.0) + 44.0
        }
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Mix | Quick::Swap | Quick::Charge(_) => ui.out.body = Some((ui.p.area().inset(12., 12.), popup_height(ui.st, q).unwrap())),
        Quick::Main => main(ui, a),
        Quick::Tray => {
            let mut a = a;
            head(ui, &mut a, tr("Show on the bar"), None);
            let n = every_tray(ui.st).len();
            if n == 0 {
                ui.center(tr("No tray icons"), a, 13.0, 400, ui.c.dim);
            } else {
                ui.out.body = Some((a, n as f32 * 46.0));
            }
        }
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Vpn => {
            let mut a = a;
            head(ui, &mut a, "VPN", None);
            ui.button(a.cut_bottom(36.0), Some(g::SETTINGS), tr("Windows settings"), Kind::Normal, page(Tile::Vpn));
            a.cut_bottom(10.0);
            let n = ui.st.net.vpns.len();
            if n == 0 {
                ui.empty(a, g::VPN, tr("No VPN is set up"), "");
            } else {
                ui.out.body = Some((a, n as f32 * 48.0));
            }
        }
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            ui.out.body = Some((a, 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + session_height(st)));
        }
        Quick::Power => power(ui, a),
    }
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

/// A wide tile: the left part switches, the arrow leads further.
#[allow(clippy::too_many_arguments)]
fn wide(ui: &mut Ui, r: Rect, t: Tile, glyph: char, title: &str, sub: &str, on: bool, act: Act, more: Option<Act>) {
    let c = ui.c;
    if on {
        ui.chosen(r, 17.0, 0.24);
    } else {
        ui.plate(r, 17.0, c.card);
    }
    // Some have nothing to switch and only lead further.
    let role = if matches!(act, Act::Open(_) | Act::Url(_)) { Role::Button } else { Role::Toggle(on) };
    let s = ui.spot(r, &pair(title, sub), 17.0, act);
    s.role = role;
    s.alt = page(t);
    let mut a = r.inset(11.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if on { c.accent } else { c.track });
    ui.p.icon(glyph, i, 16.0, if on { c.on_accent } else { c.text });
    a.cut_left(10.0);
    if let Some(m) = more {
        let b = a.cut_right(22.0);
        ui.p.icon(g::RIGHT, b, 11.0, c.dim);
        ui.spot(rect(b.x - 6.0, r.y, r.right() - b.x + 6.0, r.h), &pair(title, tr("more")), 17.0, m);
    }
    ui.text(title, rect(a.x, a.cy() - 18.0, a.w, 18.0), 13.0, 600, c.text);
    ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), 11.5, 400, c.dim);
}

fn small(ui: &mut Ui, r: Rect, t: Tile, glyph: char, label: &str, on: Option<bool>, act: Act) {
    let c = ui.c;
    let lit = on == Some(true);
    if lit {
        ui.p.fill(r, 15.0, c.accent);
    } else {
        ui.plate(r, 15.0, c.card);
    }
    ui.p.icon(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 17.0, if lit { c.on_accent } else { c.text });
    let name = rect(r.x + 2.0, r.bottom() - 25.0, r.w - 4.0, 16.0);
    // The same name as in the settings, or a shorter one where a language has no room for it.
    let short = if label == tr("Do not disturb") && ui.p.measure(label, 10.8, 400) > name.w { tr("Quiet") } else { label };
    // Some languages need a little more room. Smaller letters are a little wider in proportion.
    let size = (10.8 * (name.w - 1.0) / ui.p.measure(short, 10.8, 400)).clamp(9.6, 10.8);
    ui.center(short, name, size, 400, if lit { c.on_accent } else { c.dim });
    let s = ui.spot(r, label, 15.0, act);
    s.alt = page(t);
    if let Some(v) = on {
        s.role = Role::Toggle(v);
    }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

fn wide_tile(ui: &mut Ui, r: Rect, t: Tile) {
    let st = ui.st;
    let n = &st.net;
    let open = |q: Quick| Act::Open(What::Quick(q));
    match t {
        Tile::Network => {
            let wifi_name = n.wifi_name.as_deref().filter(|s| !s.is_empty());
            let name = wifi_name.or_else(|| (!n.name.is_empty()).then_some(n.name.as_str())).unwrap_or(tr("Not connected"));
            match n.wifi {
                Some(on) if n.wireless || wifi_name.is_some() || n.name.is_empty() => {
                    let glyph = if on {
                        if n.wireless {
                            net_glyph(st)
                        } else {
                            g::WIFI[n.bars.min(4) as usize]
                        }
                    } else {
                        g::WIFI[0]
                    };
                    wide(ui, r, t, glyph, "Wi-Fi", if on { name } else { tr("Off") }, on, Act::Wifi(!on), Some(open(Quick::Wifi)))
                }
                w => {
                    let act = if w.is_some() { open(Quick::Wifi) } else { page(t) };
                    wide(ui, r, t, net_glyph(st), tr("Network"), name, n.online, act, w.map(|_| open(Quick::Wifi)))
                }
            }
        }
        Tile::Bluetooth => {
            let on = n.bluetooth.unwrap_or(false);
            // Of several the one that needs charging first.
            let device = n.devices.iter().filter(|d| d.connected).min_by_key(|d| d.battery.unwrap_or(u8::MAX));
            let device = device.map(|d| d.battery.map_or(d.name.clone(), |v| format!("{} · {}", smooth_core::i18n::percent(v), d.name)));
            let sub = match &device {
                _ if n.bluetooth.is_none() => tr("Not available"),
                _ if !on => tr("Off"),
                Some(d) => d,
                None => tr("On"),
            };
            wide(ui, r, t, g::BLUETOOTH, "Bluetooth", sub, on, Act::Bluetooth(!on), n.bluetooth.map(|_| open(Quick::Bluetooth)));
        }
        Tile::Sound => {
            let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
            let glyph = if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER };
            wide(ui, r, t, glyph, tr("Sound"), out.map_or(tr("No output"), |d| st.audio_name(d)), !st.sound.muted && out.is_some(), Act::Mute, Some(open(Quick::Sound)));
        }
        Tile::Power => {
            let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
            let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
            wide(ui, r, t, if saver { g::LEAF } else { g::SPEED }, tr("Power"), plan, saver, open(Quick::Power), Some(open(Quick::Power)));
        }
        Tile::Vpn => {
            let on = n.vpns.iter().find(|v| v.connected);
            let sub = match &n.dialing {
                Some((_, connect)) => under_way(*connect),
                None => on.map_or(tr("Not connected"), |v| &v.name),
            };
            wide(ui, r, t, g::VPN, "VPN", sub, on.is_some(), dial(st), Some(open(Quick::Vpn)));
        }
        _ => {}
    }
}

fn small_tile(ui: &mut Ui, r: Rect, t: Tile) {
    let (st, dark) = (ui.st, ui.c.dark);
    let (mut glyph, mut name) = tile(t);
    let (on, act) = match t {
        Tile::Quiet => (Some(st.cfg.alerts.do_not_disturb), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))),
        Tile::Focus => {
            let on = st.timer.as_ref().is_some_and(|t| t.focus);
            (Some(on), if on { Act::TimerStop } else { Act::Focus })
        }
        Tile::Theme => {
            name = if dark { tr("Dark") } else { tr("Light") };
            (Some(dark), Act::Set(Rc::new(move |c| c.look.theme = if dark { Theme::Light } else { Theme::Dark })))
        }
        Tile::Screenshot => (None, Act::Url("ms-screenclip:".into())),
        Tile::ColourPicker => (None, Act::ColorPicker),
        Tile::NightLight => (st.night, st.night.map_or(page(t), |on| Act::Night(!on))),
        Tile::DarkMode => (Some(st.all_dark), Act::AllDark(!st.all_dark)),
        Tile::Airplane => (st.net.airplane, st.net.airplane.map_or(page(t), |on| Act::Airplane(!on))),
        Tile::Hotspot => (st.net.hotspot, st.net.hotspot.map_or(page(t), |on| Act::Hotspot(!on))),
        // Windows lets nobody else switch it.
        Tile::BatterySaver => (st.battery.map(|b| b.saver), page(t)),
        Tile::Microphones => {
            let quiet = st.sound.quiet == Some(true);
            (glyph, name) = if quiet { (g::MIC_OFF, tr("Muted")) } else { (g::MIC, tr("Microphone")) };
            (st.sound.quiet, st.sound.quiet.map_or(page(t), |on| Act::Quiet(!on)))
        }
        Tile::Cast => (None, Act::Url("ms-settings-connectabledevices:devicediscovery".into())),
        Tile::Project => (None, Act::Url(smooth_platform::util::system("DisplaySwitch.exe"))),
        Tile::Accessibility => (None, page(t)),
        _ => return,
    };
    small(ui, r, t, glyph, name, on, act);
}

fn small_tiles(ui: &mut Ui, mut a: Rect) {
    for row in tiles(ui.st, false).chunks(SMALL.0) {
        for (t, r) in row.iter().zip(a.cut_top(SMALL.1).columns(SMALL.0, 8.0)) {
            small_tile(ui, r, *t);
        }
        a.cut_top(8.0);
    }
}

/// What a slider is set to, at its end. The filled part may reach into the text, which changes its colour there.
fn level(ui: &mut Ui, r: Rect, v: f32, text: &str) {
    if !ui.st.cfg.quick.percent {
        return;
    }
    let (mut rest, c) = (r, ui.c);
    let full = rest.cut_left(r.h + (r.w - r.h) * v.clamp(0.0, 1.0));
    for (part, ink) in [(full, c.on_accent), (rest, c.text)] {
        ui.p.clip(part);
        ui.right(text, r.inset(14.0, 0.0), 12.5, 600, ink);
        ui.p.unclip();
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let all = tiles(st, true);
    let mut area = a.cut_top(tiles_height(all.len(), WIDE));
    for row in all.chunks(WIDE.0) {
        // One without a neighbour has the row for itself.
        for (t, r) in row.iter().zip(area.cut_top(WIDE.1).columns(row.len(), 8.0)) {
            wide_tile(ui, r, *t);
        }
        area.cut_top(8.0);
    }
    if let Some(s) = brightness(st, ui.ctx) {
        let r = a.cut_top(38.0);
        ui.slider(r, s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
        level(ui, r, s.level, &percent(s.level));
        a.cut_top(10.0);
    }
    let mut volume = a.cut_top(38.0);
    let button = volume.cut_right(38.0);
    volume.cut_right(6.0);
    let loud = if st.sound.muted { 0.0 } else { st.sound.volume };
    ui.slider(volume, loud, Some(volume_glyph(st)), tr("Volume"), Slide::Volume).alt = Act::Open(What::Quick(Quick::Sound));
    level(ui, volume, loud, &if st.sound.muted { tr("Muted").to_string() } else { percent(loud) });
    a.cut_top(10.0);

    let label = tr("Volume mixer");
    let toggle = ui.icon_button(button, if st.mixer { g::UP } else { g::DOWN }, label, Act::Mixer);
    toggle.role = Role::Toggle(st.mixer);
    toggle.tip = Some(label.into());

    // Use the tile area so the volume control and the tray stay under the pointer.
    let all = small_height(st);
    let mut area = a.cut_top(all.min((a.h - drives_height(st) - foot_height(st)).max(SMALL.1)));
    if st.mixer {
        ui.text(label, area.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        area.cut_bottom(12.0);
        ui.out.body = Some((area, session_height(st)));
    } else if area.h < all - 1.0 {
        // A low screen has no room for all of them at once.
        area.cut_bottom(8.0);
        ui.out.body = Some((area, all - 12.0));
    } else {
        small_tiles(ui, area);
    }
    for d in drives(st) {
        drive(ui, a.cut_top(46.0), d);
        a.cut_top(8.0);
    }
    let icons = tray(st);
    if !icons.is_empty() {
        let mut heading = a.cut_top(28.0).inset(4.0, 0.0);
        let label = tr("Pin icons");
        let width = ui.p.measure(label, 13.0, 600) + 40.0;
        ui.button(heading.cut_right(width), Some(g::PIN), label, Kind::Normal, Act::Open(What::Quick(Quick::Tray)));
        ui.text(tr("In the background"), heading, 12.5, 600, c.dim);
        tray_rows(ui, &mut a, &icons, TRAY_COLS);
        a.cut_top(8.0);
    }
    let mut foot = a.cut_top(36.0);
    ui.icon_button(foot.cut_right(36.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
    ui.icon_button(foot.cut_right(36.0), g::SETTINGS, tr("Settings"), Act::SettingsMenu);
    ui.icon_button(foot.cut_right(36.0), g::LOCK, tr("Lock"), Act::Session(Session::Lock));
    if let Some(b) = &st.battery {
        ui.p.icon(battery_glyph(b), foot.cut_left(24.0), 18.0, battery_color(b, &c, c.text));
        foot.cut_left(6.0);
        let left = b.minutes.map(|m| format!(" · {}", smooth_core::i18n::span(m as i64 * 60))).unwrap_or_default();
        let text = smooth_core::i18n::percent(b.percent) + &left;
        let w = ui.p.measure(&text, 12.5, 400) + 2.0;
        ui.text(&text, foot.cut_left(w), 12.5, 400, c.dim);
        foot.cut_left(14.0);
    }
    if let Some(m) = st.in_use.microphone.first() {
        ui.p.icon(g::MIC, foot.cut_left(20.0), 14.0, c.warn);
        foot.cut_left(6.0);
        let name = st.app_name(m);
        let whole = tr("{} is listening").replace("{}", &name);
        // Next to the battery there is often only room for the name.
        ui.text(if ui.p.measure(&whole, 12.5, 400) <= foot.w { &whole } else { &name }, foot, 12.5, 400, c.dim);
    }
}

/// A click opens it, the button lets go of it.
fn drive(ui: &mut Ui, r: Rect, d: &Drive) {
    let c = ui.c;
    let (name, going) = (d.name(), ui.st.ejecting.contains(&d.number));
    let free = || d.free().map(|n| tr("{} free").replace("{}", &bytes(n))).unwrap_or_default();
    let sub = if going { tr("Ejecting…").into() } else { free() };
    ui.card(r);
    let mut q = r.inset(14.0, 0.0);
    ui.p.icon(g::USB, q.cut_left(20.0), 16.0, c.text);
    q.cut_left(12.0);
    let label = tr("Eject");
    let b = q.cut_right(ui.p.measure(label, 12.0, 600) + 24.0);
    let b = b.center(b.w, 28.0);
    q.cut_right(8.0);
    ui.text(&name, if sub.is_empty() { q } else { rect(q.x, q.y + 5.0, q.w, 19.0) }, 13.0, 600, c.text);
    ui.text(&sub, rect(q.x, q.y + 23.0, q.w, 16.0), 11.5, 400, c.dim);
    if let Some(first) = d.disks.first().filter(|_| !going) {
        ui.spot(r, &name, 16.0, Act::Url(format!("{}:\\", first.letter))).detail = sub;
        ui.plate(b, 10.0, c.track);
        ui.center(label, b, 12.0, 600, c.text);
        ui.spot(b, &pair(label, name), 10.0, Act::Eject(d.number));
    }
}

/// What the battery is doing, in words.
pub fn battery(b: &smooth_platform::power::Battery) -> String {
    if b.charging {
        tr("Charging").to_string()
    } else if b.plugged {
        tr("Plugged in").to_string()
    } else {
        b.minutes.map_or(tr("On battery").to_string(), |m| tr("{} left").replace("{}", &smooth_core::i18n::span(m as i64 * 60)))
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let mut foot = a.cut_bottom(36.0);
    if on {
        let refresh = foot.cut_left(132.0);
        foot.cut_left(8.0);
        if st.net.scanning {
            ui.button(refresh, None, tr("Refreshing…"), Kind::Quiet, Act::None).glow = None;
        } else {
            ui.button(refresh, Some(g::REFRESH), tr("Refresh"), Kind::Normal, Act::RefreshWifi);
        }
    }
    ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], tr("Looking for networks…"), "");
    } else {
        let ask = st.wifi_ask.as_deref().is_some_and(|ssid| st.net.networks.iter().any(|w| w.ssid == ssid));
        let more = ask as usize + st.net.networks.iter().filter(|w| opened(st, w)).count();
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + more as f32 * 46.0));
    }
}

/// What a click on a paired device does. Only headphones and speakers can be asked, and one that was asked is left alone
/// until it has answered. Windows knows more about the others.
fn device(st: &State, d: &Bluetooth) -> Option<Act> {
    match st.net.asked(d) {
        Some(a) if !a.failed => None,
        _ if d.audio => Some(Act::Device(d.container, !d.connected)),
        _ => Some(Act::Url(DEVICES.into())),
    }
}

/// Whether there are buttons under a network: when the one in use was clicked, and when a saved one could not be joined.
/// Its password may have changed, and Windows asks for the new one only after the old one is forgotten.
fn opened(st: &State, w: &Wifi) -> bool {
    let is = |n: &Option<String>| n.as_deref() == Some(&w.ssid);
    !is(&st.net.joining) && if w.connected { is(&st.wifi_open) } else { w.known && is(&st.net.failed) }
}

/// What a click on a network does. The one in use is not given up before somebody has seen what the button says,
/// and one that is being joined is left alone.
fn click(st: &State, w: &Wifi) -> Option<Act> {
    match () {
        _ if st.net.joining.as_deref() == Some(&w.ssid) => None,
        _ if w.connected => Some(Act::Network(w.ssid.clone())),
        _ => Some(Act::Connect(w.ssid.clone(), w.secure && !w.known)),
    }
}

/// What a click on the tile does: with a single VPN there is nothing to choose.
fn dial(st: &State) -> Act {
    let all = &st.net.vpns;
    match (all.iter().find(|v| v.connected), all.as_slice()) {
        _ if st.net.dialing.is_some() => Act::Open(What::Quick(Quick::Vpn)),
        (Some(v), _) => Act::Vpn(v.name.clone(), false),
        (_, [v]) => Act::Vpn(v.name.clone(), true),
        (_, []) => page(Tile::Vpn),
        _ => Act::Open(What::Quick(Quick::Vpn)),
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url(DEVICES.into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(12.0);
        ui.card(r);
        r = r.inset(16.0, 0.0);
        let ring = r.cut_left(44.0);
        let col = battery_color(b, &c, c.good);
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&smooth_core::i18n::percent(b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        ui.text(&battery(b), rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    if let Some(m) = st.mode {
        ui.text(tr("Mode"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text(tr("Plan"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    ui.button(a.cut_bottom(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
    a.cut_bottom(8.0);
    ui.out.body = Some((a, st.plans.len() as f32 * 42.0));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    if on {
        ui.chosen(r, 12.0, 0.22);
    } else {
        ui.plate(r, 12.0, c.card);
    }
    let mut a = r.inset(14.0, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, 12.0, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Mix => mix(ui, a),
        Quick::Charge(key) => charge(ui, a, key),
        Quick::Swap => swap(ui, a, false),
        Quick::Tray => {
            for i in every_tray(st) {
                let r = a.cut_top(46.0).inset(0.0, 2.0);
                let key = st.tray[i].pin_key.clone();
                let label = tray_label(st, i);
                let on = st.cfg.bar.tray_pins.contains(&key);
                let hidden = st.cfg.bar.tray_hidden.contains(&key);
                ui.plate(r, 13.0, c.card);
                let mut row = r.inset(12.0, 0.0);
                if hidden {
                    let label = tr("Show again");
                    let w = ui.p.measure(label, 13.0, 600) + 24.0;
                    ui.button(row.cut_right(w).center(w, 28.0), None, label, Kind::Normal, toggle_hidden(key));
                    row.cut_right(8.0);
                } else {
                    ui.toggle(r, 12.0, 13.0, on, &label, toggle_pin(key.clone()));
                    row.cut_right(50.0);
                    ui.icon_button(row.cut_right(28.0).center(28.0, 28.0), g::HIDE, tr("Hide this icon"), toggle_hidden(key)).tip = Some(tr("Hide this icon").into());
                    row.cut_right(6.0);
                }
                ui.picture(&IconRef::File(format!("tray:{i}")), row.cut_left(22.0).center(16.0, 16.0));
                row.cut_left(10.0);
                ui.text(&label, row, 13.0, 500, if hidden { c.dim } else { c.text });
            }
        }
        Quick::Wifi => {
            for w in &st.net.networks {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let act = click(st, w);
                let joining = act.is_none();
                if let Some(act) = act {
                    ui.spot(r, &w.ssid, 12.0, act).role = Role::Radio(w.connected);
                }
                let mut r = r.inset(12.0, 0.0);
                ui.p.icon(g::WIFI[(w.signal as usize / 25).clamp(1, 4)], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if joining {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text(tr("Connecting…"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text(tr("Connected"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text(tr("Could not connect"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.warn);
                } else {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                }
                if opened(st, w) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    if st.wifi_forget.as_deref() == Some(&w.ssid) {
                        ui.button(f.cut_right(84.0), None, tr("Forget"), Kind::Primary, Act::Forget(w.ssid.clone()));
                        f.cut_right(8.0);
                        ui.button(f.cut_right(84.0), None, tr("Cancel"), Kind::Normal, Act::AskForget(None));
                        f.cut_right(8.0);
                        f.cut_left(12.0);
                        ui.text(tr("Forget this network?"), f, 13.0, 400, c.text);
                    } else {
                        if w.connected {
                            let half = if w.known { (f.w - 8.0) / 2.0 } else { f.w };
                            ui.button(f.cut_left(half), None, tr("Disconnect"), Kind::Normal, Act::Disconnect);
                            f.cut_left(8.0);
                        }
                        if w.known {
                            ui.button(f, None, tr("Forget"), Kind::Normal, Act::AskForget(Some(w.ssid.clone())));
                        }
                    }
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(4.0);
                    let eye = f.cut_right(34.0);
                    ui.icon_button(eye, if st.wifi_show { g::HIDE } else { g::SEE }, tr("Show password"), Act::ShowPassword).role = Role::Toggle(st.wifi_show);
                    f.cut_right(4.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
                }
            }
        }
        Quick::Bluetooth => {
            for d in &st.net.devices {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let (sub, col) = match st.net.asked(d) {
                    Some(a) if !a.failed => (under_way(a.connect), c.dim),
                    Some(a) => (if a.connect { tr("Could not connect") } else { tr("That did not work") }, c.warn),
                    None => (if d.connected { tr("Connected") } else { tr("Paired") }, c.dim),
                };
                line(ui, r, (Tile::Bluetooth, device_glyph(d.kind)), &d.name, (sub, col), d.connected, d.battery, device(st, d));
            }
        }
        Quick::Vpn => {
            for v in &st.net.vpns {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let (sub, act) = match &st.net.dialing {
                    Some((name, connect)) if *name == v.name => (under_way(*connect), None),
                    _ => (if v.connected { tr("Connected") } else { tr("Not connected") }, Some(Act::Vpn(v.name.clone(), !v.connected))),
                };
                line(ui, r, (Tile::Vpn, g::VPN), &v.name, (sub, c.dim), v.connected, None, act);
            }
        }
        Quick::Sound => {
            // Windows also has spatial sound, and an output of its own for each app.
            part(ui, a.cut_top(28.0), tr("Play through"), "ms-settings:sound");
            for d in &st.sound.devices {
                let r = a.cut_top(44.0).inset(0.0, 2.0);
                choice(ui, r, st.audio_name(d), d.id == st.sound.device, Act::Output(d.id.clone()));
            }
            a.cut_top(12.0);
            part(ui, a.cut_top(28.0), tr("Apps"), "ms-settings:apps-volume");
            a.cut_top(4.0);
            sessions(ui, a);
        }
        Quick::Power => {
            for p in &st.plans {
                choice(ui, a.cut_top(42.0).inset(0.0, 2.0), &p.name, p.active, Act::Plan(p.id));
            }
        }
        Quick::Main if st.mixer => sessions(ui, a),
        Quick::Main => small_tiles(ui, a),
    }
}

/// A heading with the way to the page of Windows that can do more.
fn part(ui: &mut Ui, r: Rect, title: &str, page: &str) {
    let mut r = r.inset(4.0, 0.0);
    let more = tr("Windows settings");
    let b = ui.icon_button(r.cut_right(28.0).center(28.0, 28.0), g::SETTINGS, &pair(title, more), Act::Url(page.into()));
    b.tip = Some(more.into());
    ui.text(title, r, 12.5, 600, ui.c.dim);
}

fn under_way(connect: bool) -> &'static str {
    if connect {
        tr("Connecting…")
    } else {
        tr("Disconnecting…")
    }
}
/// Something that can be connected, and how things stand. Without anything to do it is left alone.
#[allow(clippy::too_many_arguments)]
fn line(ui: &mut Ui, r: Rect, (t, glyph): (Tile, char), name: &str, (sub, col): (&str, smooth_core::color::Color), on: bool, battery: Option<u8>, act: Option<Act>) {
    let c = ui.c;
    let mut q = r.inset(12.0, 0.0);
    ui.p.icon(glyph, q.cut_left(20.0), 15.0, if on { c.accent } else { c.dim });
    q.cut_left(12.0);
    match &act {
        Some(Act::Device(_, connect) | Act::Vpn(_, connect)) => {
            let label = if *connect { tr("Connect") } else { tr("Disconnect") };
            let b = q.cut_right(ui.p.measure(label, 12.0, 600) + 22.0);
            let b = b.center(b.w, 28.0);
            ui.plate(b, 10.0, c.track);
            ui.center(label, b, 12.0, 600, c.text);
        }
        Some(_) => ui.p.icon(g::RIGHT, q.cut_right(12.0), 11.0, c.faint),
        None => {}
    }
    if let Some(b) = battery {
        q.cut_right(if act.is_some() { 10.0 } else { 0.0 });
        ui.right(&smooth_core::i18n::percent(b), q.cut_right(44.0), 12.5, 600, device_color(b, &c));
    }
    q.cut_right(8.0);
    ui.text(name, rect(q.x, q.y + 4.0, q.w, 20.0), 13.0, 600, c.text);
    ui.text(sub, rect(q.x, q.y + 22.0, q.w, 16.0), 11.5, 400, col);
    if let Some(act) = act {
        let s = ui.spot(r, name, 12.0, act);
        s.detail = sub.into();
        s.alt = page(t);
    }
}

fn session_height(st: &State) -> f32 {
    st.sound.sessions.len().max(1) as f32 * 56.0
}

fn sessions(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.sound.sessions.is_empty() {
        ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
    }
    for s in &st.sound.sessions {
        let mut r = a.cut_top(56.0).inset(4.0, 2.0);
        let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
        let i = r.cut_left(32.0).center(30.0, 30.0);
        if s.exe.is_empty() {
            ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
        } else {
            ui.picture(&IconRef::App(s.exe.clone()), i);
        }
        ui.spot(i, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 9.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
        r.cut_left(12.0);
        let mut top = r.cut_top(24.0);
        ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(64.0), 11.5, 400, c.dim);
        ui.text(&name, top, 12.5, 600, c.text);
        // The handle reaches past the end of the line, which leaves it that much room.
        let line = rect(r.x, r.y, r.w - 3.0, 18.0);
        let v = if s.muted { 0.0 } else { s.volume };
        let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
        ui.p.fill(b, 3.0, c.track);
        ui.p.fill(rect(b.x, b.y, (b.w * v).max(6.0), 6.0), 3.0, c.accent);
        ui.p.circle(b.x + b.w * v, b.cy(), 7.0, c.accent.mix(c.text, 0.35));
        let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
}

fn popup_height(st: &State, q: Quick) -> Option<f32> {
    Some(match q {
        Quick::Mix => mix_height(st),
        Quick::Charge(Some(_)) => 260.,
        Quick::Charge(None) => 146.,
        Quick::Swap => swap_height(st, false).clamp(150., 510.),
        _ => return None,
    })
}
fn popup(q: Quick) -> Act {
    Act::Open(What::Quick(q))
}
fn mixer_devices(st: &State, mic: bool) -> (&[smooth_platform::audio::Device], &str) {
    if mic {
        (&st.sound.inputs, &st.sound.input)
    } else {
        (&st.sound.devices, &st.sound.device)
    }
}
fn drawer_full(st: &State) -> f32 {
    st.mix_open.map_or(0., |mic| mixer_devices(st, mic).0.iter().filter(|d| !st.cfg.winutil.mixer_hidden.contains(&d.id)).count().max(1) as f32 * 38. + 60.)
}
fn drawer_height(st: &State) -> f32 {
    drawer_full(st) * (1. - (1. - st.drawer_progress).powi(3))
}
fn mix_sessions(st: &State) -> Vec<&smooth_platform::audio::Session> {
    let prefs = &st.cfg.winutil;
    let mut list = st.sound.sessions.iter().filter(|s| !prefs.playing_only || s.playing).collect::<Vec<_>>();
    list.sort_by_key(|s| prefs.mixer_pins.iter().position(|id| id == &s.exe).unwrap_or(usize::MAX));
    list
}
pub(super) fn mix_height(st: &State) -> f32 {
    62. + drawer_height(st) + 42. * mix_sessions(st).len().max(1) as f32
}
fn device_face<'a>(st: &'a State, d: Option<&'a smooth_platform::audio::Device>, mic: bool) -> (char, &'a str, &'a str) {
    let Some(d) = d else { return (if mic { g::MIC } else { g::SPEAKER }, tr("Not connected"), "") };
    let label = st.audio_name(d);
    let (name, sub) = label.split_once(" (").map(|(a, b)| (a, b.trim_end_matches(')'))).unwrap_or((label, ""));
    let lower = d.name.to_lowercase();
    let glyph = if mic {
        g::MIC
    } else if d.headphones || lower.contains("headset") || lower.contains("buds") {
        g::HEADPHONES
    } else if d.display || lower.contains("monitor") || lower.contains("hdmi") || lower.contains("display") || lower.contains("nvidia") {
        '\u{e7f4}'
    } else {
        g::SPEAKER
    };
    let sub = if sub.is_empty() && st.cfg.winutil.aliases.contains_key(&d.id) { d.name.split_once(" (").map_or(d.name.as_str(), |(_, s)| s.trim_end_matches(')')) } else { sub };
    (glyph, name, sub)
}
fn mix_slider(ui: &mut Ui, mut line: Rect, label: &str, v: f32, muted: bool, action: Slide) {
    let c = ui.c;
    ui.right(&format!("{:.0}", v * 100.), line.cut_right(36.), 13., 600, c.dim);
    line.cut_left(9.);
    let v = v.clamp(0., 1.);
    let x = line.x + 7. + (line.w - 14.) * v;
    ui.p.fill(rect(line.x, line.cy() - 2.5, line.w, 5.), 2.5, c.track);
    ui.p.fill(rect(line.x, line.cy() - 2.5, x - line.x, 5.), 2.5, if muted { c.faint } else { smooth_core::color::rgb(0x508ef6) });
    ui.p.circle(x, line.cy() + 1., 8.5, smooth_core::color::Color::BLACK.alpha(0.18));
    ui.p.circle(x, line.cy(), 7.5, smooth_core::color::Color::WHITE);
    let spot = ui.spot(line.center(line.w - 14., 26.), label, 0., Act::Slide(action));
    spot.glow = None;
    spot.role = Role::Slider;
    spot.value = v;
    spot.tip = Some(label.into());
}
pub(super) fn mix(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let sound = &st.sound;
    let header = a.cut_top(50.);
    for (i, tile) in header.columns(2, 7.).into_iter().enumerate() {
        let mic = i == 1;
        let (devices, selected) = mixer_devices(st, mic);
        let dev = devices.iter().find(|d| d.id == selected);
        let (glyph, name, sub) = device_face(st, dev, mic);
        let open = st.mix_open == Some(mic);
        let muted = if mic { sound.quiet == Some(true) } else { sound.muted };
        ui.plate(tile, 11., if open { c.raised } else { c.card });
        let spot = ui.spot(tile, name, 11., Act::MixDrawer(mic));
        spot.tip = dev.map(|d| d.name.clone());
        spot.alt = Act::WinUtil(13);
        let mut q = tile;
        let icon = q.cut_left(41.).center(32., 32.);
        if muted {
            ui.p.fill(icon, 9., c.bad.alpha(0.2));
        }
        ui.p.icon(
            if !muted {
                glyph
            } else if mic {
                g::MIC_OFF
            } else if glyph == g::HEADPHONES {
                glyph
            } else {
                g::MUTE
            },
            icon,
            17.,
            if muted { c.bad } else { c.text },
        );
        if muted && glyph == g::HEADPHONES {
            ui.p.contours(&[vec![(0., 1.4), (1.4, 0.), (18., 16.6), (16.6, 18.)]], icon.center(18., 18.), c.bad);
        }
        let mute = if mic { Act::Quiet(!muted) } else { Act::Mute };
        let text = if muted {
            tr("Unmute")
        } else if mic {
            tr("Mute microphones")
        } else {
            tr("Mute")
        };
        let b = ui.spot(icon, text, 9., mute);
        b.role = Role::Toggle(muted);
        b.tip = Some(text.into());
        ui.p.icon(if open { g::UP } else { g::DOWN }, q.cut_right(25.), 10., c.dim);
        let sub = if muted { tr("Muted") } else { sub };
        if !sub.is_empty() {
            q = q.inset(0., 5.);
            ui.text(name, q.cut_top(22.), 14., 600, c.text);
            ui.text(sub, q, 12., 500, c.dim);
        } else {
            ui.text(name, q, 14., 600, c.text);
        }
    }
    a.cut_top(6.);
    if let Some(mic) = st.mix_open {
        let (devices, selected) = mixer_devices(st, mic);
        let drawer = a.cut_top(drawer_height(st));
        let devices = devices.iter().filter(|d| !st.cfg.winutil.mixer_hidden.contains(&d.id)).collect::<Vec<_>>();
        let before = ui.out.spots.len();
        ui.p.clip(drawer);
        ui.plate(drawer, 12., c.card);
        let mut inner = rect(drawer.x, drawer.y, drawer.w, drawer_full(st)).inset(5., 4.);
        if devices.is_empty() {
            ui.center(tr("Not connected"), inner.cut_top(38.), 13., 500, c.dim);
        }
        for &d in &devices {
            let row = inner.cut_top(38.);
            let on = d.id == selected;
            if on {
                ui.p.fill(row, 9., smooth_core::color::rgb(0x508ef6).alpha(0.22));
            }
            let (glyph, name, sub) = device_face(st, Some(d), mic);
            let mut q = row.inset(4., 0.);
            ui.p.icon(glyph, q.cut_left(33.), 17., if on { c.text } else { c.dim });
            q.cut_left(6.);
            if on {
                ui.p.icon(g::CHECK, q.cut_right(23.), 12., c.accent);
            }
            if !sub.is_empty() {
                let w = (ui.p.measure(sub, 12., 500) + 6.).min(q.w * 0.49);
                ui.right(sub, q.cut_right(w), 12., 500, c.dim);
                q.cut_right(8.);
            }
            ui.text(name, q, 14., 600, c.text);
            let spot = ui.spot(row, st.audio_name(d), 9., Act::Endpoint(d.id.clone()));
            spot.role = Role::Radio(on);
            spot.tip = Some(d.name.clone());
        }
        inner.cut_top(4.);
        ui.p.fill(inner.cut_top(1.), 0., c.line);
        let mut line = inner.inset(4., 0.);
        let (glyph, _, _) = device_face(st, devices.iter().copied().find(|d| d.id == selected), mic);
        ui.p.icon(glyph, line.cut_left(34.), 17., c.dim);
        if mic {
            mix_slider(ui, line, tr("Microphone"), sound.input_volume, sound.quiet == Some(true), Slide::InputVolume)
        } else {
            mix_slider(ui, line, tr("Volume"), sound.volume, sound.muted, Slide::Volume)
        }
        ui.p.unclip();
        if st.drawer_progress < 1. || st.closing_drawer {
            ui.out.spots.truncate(before);
        }
    }
    a.cut_top(6.);
    let sessions = mix_sessions(st);
    if sessions.is_empty() {
        ui.center(tr("Nothing is playing"), a, 13., 400, c.dim);
    }
    for s in sessions {
        let mut line = a.cut_top(42.).inset(8., 0.);
        let name = if s.exe.is_empty() { tr("System sounds").into() } else { st.app_name(&s.exe) };
        let icon = line.cut_left(34.).center(26., 26.);
        if s.exe.is_empty() {
            ui.p.icon(g::SPEAKER, icon, 18., c.dim)
        } else {
            ui.picture(&IconRef::App(s.exe.clone()), icon)
        }
        let b = ui.spot(icon, &name, 9., Act::MuteApp(s.exe.clone(), !s.muted));
        b.tip = Some(name.clone());
        b.alt = Act::Set(std::rc::Rc::new({
            let exe = s.exe.clone();
            move |c| smooth_core::config::WinUtil::toggle(&mut c.winutil.mixer_pins, exe.clone())
        }));
        b.role = Role::Toggle(s.muted);
        if st.cfg.winutil.mixer_pins.contains(&s.exe) {
            ui.p.circle(icon.right() - 1., icon.y + 2., 3., c.accent);
        }
        if s.muted {
            ui.p.fill(icon, 8., c.solid.alpha(0.68));
            ui.p.icon(g::MUTE, icon, 16., c.bad);
        }
        mix_slider(ui, line, &name, s.volume, s.muted, Slide::App(s.exe.clone()));
    }
}
pub(super) fn remaining(d: &winutil::Battery) -> String {
    let Some(p) = d.percent else { return tr("Not connected").into() };
    if d.charging {
        format!("{p}% · {}", tr("Charging"))
    } else if let Some(hours) = winutil::charge::hours(&d.id) {
        format!("{p}% · {}", tr("~{}h remaining").replace("{}", &hours.to_string()))
    } else {
        format!("{p}%")
    }
}
fn last_charge(data: &[winutil::charge::Point]) -> Option<u64> {
    data.iter().enumerate().rev().find(|&(i, p)| p.2 || i > 0 && p.1 >= data[i - 1].1.saturating_add(3)).map(|(_, p)| p.0)
}
fn charge_parts(st: &State, id: &str) -> Vec<(i32, i32)> {
    if st.charge_demo && id == "demo2" {
        vec![(1, 15), (2, 23), (3, 68)]
    } else {
        winutil::parts(id)
    }
}

fn ear_levels(parts: &[(i32, i32)]) -> String {
    [(1, "L"), (2, "R")].into_iter().filter_map(|(id, label)| parts.iter().find(|(part, _)| *part == id).map(|(_, p)| format!("{label} {p}%"))).collect::<Vec<_>>().join("   ")
}

#[test]
fn earbuds_keep_sides_in_order_and_case_separate() {
    assert_eq!(ear_levels(&[(2, 95), (3, 68), (1, 96)]), "L 96%   R 95%");
    assert_eq!(ear_levels(&[(2, 100)]), "R 100%");
    assert_eq!(ear_levels(&[(3, 68)]), "");
}

pub(super) fn history(ui: &mut Ui, mut a: Rect, id: &str, in_settings: bool) {
    let c = ui.c;
    ui.plate(a, 14., c.card);
    a = a.inset(14., 9.);
    let top = a.cut_top(30.);
    let days = ui.st.range_days;
    let items = [(1, "24 h"), (7, "7 d"), (30, "30 d")].map(|(n, t)| (t.to_string(), n == days, Act::RangeDays(n)));
    ui.segments(top.center(192., 30.), &items);
    let labels = a.cut_bottom(20.);
    a.cut_bottom(6.);
    a.cut_top(5.);
    let now = winutil::charge::now();
    let span = u64::from(days) * 86400;
    let last = labels.columns(5, 0.);
    for (i, r) in last.into_iter().enumerate() {
        let back = span * (4 - i as u64) / 4;
        let label = if i == 4 {
            tr("now").into()
        } else if days == 1 {
            format!("−{} h", back / 3600)
        } else {
            let date = ui.st.today().add(-((back as i64 - ui.st.now.rem_euclid(86400) + 86399) / 86400));
            format!("{:02}.{:02}", date.d, date.m)
        };
        ui.center(&label, r, 11., 500, c.dim);
    }
    let data = winutil::charge::points(id);
    let mut buckets = [None; 169];
    for &(time, p, _) in &data {
        let age = now.saturating_sub(time);
        if age <= span {
            buckets[168 - (age * 168 / span) as usize] = Some(p as f32 / 100.);
        }
    }
    let parts = charge_parts(ui.st, id)
        .into_iter()
        .filter(|(part, _)| in_settings || !matches!(part, 1 | 2))
        .map(|(part, p)| {
            format!(
                "{} {p}%",
                match part {
                    1 => "L",
                    2 => "R",
                    _ => tr("Case"),
                }
            )
        })
        .collect::<Vec<_>>()
        .join("   ");
    if !parts.is_empty() {
        ui.center(&parts, a.cut_top(21.), 12., 600, c.text);
    }
    let mut info = Vec::new();
    if let Some(t) = last_charge(&data) {
        let local = ui.st.now - now.saturating_sub(t) as i64;
        let date = ui.st.today().add(local.div_euclid(86400) - ui.st.now.div_euclid(86400));
        let elapsed = format!("{:02}.{:02} {:02}:{:02}", date.d, date.m, local.rem_euclid(86400) / 3600, local.rem_euclid(3600) / 60);
        info.push(tr("Last charge: {}").replace("{}", &elapsed));
    }
    if let Some(hours) = winutil::charge::hours(id) {
        info.push(tr("~{}h remaining").replace("{}", &hours.to_string()));
    }
    if !info.is_empty() {
        let all = info.join(" · ");
        if ui.p.measure(&all, 11., 500) > a.w {
            for text in info.iter().rev() {
                ui.center(text, a.cut_bottom(18.), 11., 500, c.dim);
            }
        } else {
            ui.center(&all, a.cut_bottom(23.), 11., 500, c.dim);
        }
    }
    for y in [a.y, a.cy(), a.bottom()] {
        ui.p.fill(rect(a.x, y, a.w, 1.), 0., c.line);
    }
    if ui.st.charge_demo {
        for (i, p) in buckets.iter_mut().enumerate() {
            *p = Some(if i < 52 { 0.48 - (i / 18) as f32 * 0.06 } else { 1.0 - ((i - 52) / 24) as f32 * 0.07 });
        }
    }
    let step = a.w / 168.;
    let mut series = Vec::new();
    for (i, v) in buckets.into_iter().chain([None]).enumerate() {
        if let Some(p) = v {
            series.push(p)
        } else if let Some(p) = series.last().copied() {
            let x = a.x + (i - series.len()) as f32 * step;
            let w = (series.len() - 1) as f32 * step;
            ui.p.chart(rect(x, a.y, w, a.h), &series, 2., c.good, true);
            ui.p.circle(x + w, a.bottom() - p * a.h, 3., c.good);
            series.clear();
        }
    }
    if buckets.iter().flatten().count() < 2 {
        ui.center(tr("Collecting battery history"), a, 12., 500, c.dim);
    }
}
fn charge(ui: &mut Ui, mut a: Rect, key: Option<u64>) {
    let (st, c) = (ui.st, ui.c);
    let devices = &st.receivers;
    let color = |d: &winutil::Battery| match d.percent {
        None => c.faint,
        Some(_) if d.charging => c.good,
        Some(0..=19) => c.bad,
        Some(20..=49) => c.warn,
        _ => c.good,
    };
    let pct = |d: &winutil::Battery| d.percent.map_or("—".into(), |v| format!("{v}%"));
    if let Some(k) = key {
        let mut h = a.cut_top(40.);
        ui.icon_button(h.cut_left(31.), g::BACK, tr("Back"), popup(Quick::Charge(None)));
        if let Some(d) = devices.iter().find(|d| device_key(&d.id) == k) {
            ui.p.icon(d.icon, h.cut_left(30.), 18., c.text);
            let ears = ear_levels(&charge_parts(st, &d.id));
            if ears.is_empty() {
                ui.right(&pct(d), h.cut_right(64.), 19., 600, color(d));
            } else {
                let width = ui.p.measure(&ears, 11., 600).max(56.) + 8.;
                let mut status = h.cut_right(width);
                ui.right(&pct(d), status.cut_top(23.), 18., 600, color(d));
                ui.right(&ears, status, 11., 600, c.dim);
            }
            ui.text(st.receiver_name(d), h, 14., 600, c.text);
            a.cut_top(6.);
            history(ui, a, &d.id, false);
        } else {
            ui.center(tr("Not connected"), a, 13., 500, c.dim);
        }
        return;
    }
    if devices.is_empty() {
        ui.empty(a, g::HEADPHONES, tr("Devices"), tr("Not connected"));
        return;
    }
    let n = devices.len();
    let width = (a.w / n as f32).min(166.);
    let area = a.center(width * n as f32, 146.);
    for (tile, d) in area.columns(n, 4.).into_iter().zip(devices) {
        battery_tile(ui, tile, d, false);
    }
}
pub(super) fn battery_tile(ui: &mut Ui, mut tile: Rect, d: &winutil::Battery, settings: bool) {
    let (st, c) = (ui.st, ui.c);
    let name = st.receiver_name(d);
    let key = device_key(&d.id);
    let on = settings && st.device_detail == Some(key);
    if settings {
        ui.plate(tile, 16., if on { c.raised } else { c.card });
        if st.drop_row == Some(RowKey::Device(key)) {
            ui.p.stroke(tile.inset(1., 1.), 16., 2., c.accent);
        }
        tile = tile.inset(8., 6.);
    }
    let mut r = tile;
    let circle = r.cut_top(94.);
    let radius = (circle.w * 0.43).min(37.);
    let color = match d.percent {
        None => c.faint,
        Some(_) if d.charging => c.good,
        Some(0..=19) => c.bad,
        Some(20..=49) => c.warn,
        _ => c.good,
    };
    ui.p.ring(circle.cx(), circle.cy(), radius, 6., d.percent.unwrap_or_default() as f32 / 100. * (1. - (1. - st.ring_progress).powi(3)), color, c.track);
    ui.p.icon(d.icon, circle, 22., c.text);
    ui.center(&d.percent.map_or("—".into(), |v| format!("{v}%")), r.cut_top(28.), 21., 600, c.text);
    let font = if ui.p.measure(name, 13., 500) > r.w { 11. } else { 13. };
    ui.center(name, r.cut_top(24.), font, 500, c.dim);
    let spot = ui.spot(tile, name, 14., if settings { Act::DeviceDetail(key) } else { popup(Quick::Charge(Some(key))) });
    spot.tip = Some(format!("{name} · {}", remaining(d)));
    spot.alt = Act::WinUtil(1);
}
fn steam_list(st: &State, settings: bool) -> Vec<&smooth_platform::swap::User> {
    let prefs = &st.cfg.winutil;
    let search = st.draft(Field::SwapSearch).trim().to_lowercase();
    let mut list = st
        .steam
        .list
        .iter()
        .filter(|u| {
            settings
                || Some(u.id) != st.steam.active
                    && (search.is_empty() || account_name(u, prefs.private_logins).to_lowercase().contains(&search) || !prefs.private_logins && u.login.to_lowercase().contains(&search))
        })
        .collect::<Vec<_>>();
    if settings || st.swap_sort == 0 {
        let order = st.steam.ordered(&prefs.steam_order);
        list.sort_by_key(|u| order.iter().position(|&id| u.id == id));
    } else if st.swap_sort == 2 {
        list.sort_by_cached_key(|u| account_name(u, prefs.private_logins).to_lowercase());
    }
    if !settings && st.swap_sort == 0 && prefs.steam_order.is_empty() {
        list.sort_by_key(|u| !prefs.steam_stars.contains(&u.id));
    }
    list
}
pub(super) fn swap_height(st: &State, settings: bool) -> f32 {
    if st.steam.list.is_empty() {
        return 150.;
    }
    let active = if st.steam.active.is_some() { 82. } else { 0. };
    active + if settings { 12. } else { 44. } + steam_list(st, settings).len().max(1) as f32 * 60.
}
fn avatar(st: &State, u: &smooth_platform::swap::User) -> Option<std::rc::Rc<smooth_compose::Bitmap>> {
    if st.steam.folder.as_os_str().is_empty() {
        return None;
    }
    st.icon(&format!("{}{}", crate::icons::FACE, st.steam.avatar(u.id)))
}
fn face(ui: &Ui, u: &smooth_platform::swap::User, r: Rect) {
    if let Some(b) = avatar(ui.st, u) {
        ui.p.image(&b, r, r.w * 0.26, 1.);
    } else {
        let color = smooth_core::color::Color::from_hsl((u.id % 360) as f32, 0.42, 0.36);
        ui.p.fill(r, r.w * 0.26, color);
        ui.center(&account_name(u, ui.st.cfg.winutil.private_logins).chars().take(1).collect::<String>().to_uppercase(), r, r.h * 0.47, 600, smooth_core::color::Color::WHITE);
    }
}
fn account_name(u: &smooth_platform::swap::User, private: bool) -> &str {
    if private && (u.persona.is_empty() || u.persona.eq_ignore_ascii_case(&u.login)) {
        return "Steam";
    }
    if u.persona.is_empty() {
        &u.login
    } else {
        &u.persona
    }
}
fn last_seen(t: u64) -> String {
    if t == 0 {
        return String::new();
    }
    let hours = (smooth_platform::util::now() as u64).saturating_sub(t) / 3600;
    match hours {
        0 => tr("now").into(),
        1..=23 => format!("{hours} h"),
        24..=167 => format!("{} d", hours / 24),
        _ => format!("{} w", hours / 168),
    }
}
fn profile_color(id: u64) -> smooth_core::color::Color {
    smooth_core::color::Color::from_hsl(((id % 360) * 137 % 360) as f32, 0.65, 0.4)
}
pub(super) fn swap(ui: &mut Ui, mut a: Rect, settings: bool) {
    use smooth_core::color::{rgb, Color};
    let (st, c) = (ui.st, ui.c);
    if st.steam.list.is_empty() {
        ui.empty(a, g::APPS, "Swap", tr("Sign in to Steam first"));
        return;
    }
    if let Some(u) = st.steam.list.iter().find(|u| Some(u.id) == st.steam.active) {
        let card = a.cut_top(82.);
        let color = profile_color(u.id);
        let base = rgb(0x18181b);
        ui.p.fill_gradient(card, 12., &[(0., base.mix(color, 0.74)), (1., base.mix(color, 0.21))], true);
        ui.p.stroke(card.inset(0.5, 0.5), 12., 1., Color::WHITE.alpha(0.09));
        let mut t = card.inset(13., 0.);
        face(ui, u, t.cut_left(54.).center(54., 54.));
        t.cut_left(13.);
        ui.text(account_name(u, st.cfg.winutil.private_logins), rect(t.x, t.cy() - 24., t.w, 25.), 18., 600, Color::WHITE);
        ui.text(if st.cfg.winutil.private_logins { tr("Signed in") } else { &u.login }, rect(t.x, t.cy() + 1., t.w, 22.), 13., 500, Color::WHITE.alpha(0.76));
        ui.spot(card, account_name(u, st.cfg.winutil.private_logins), 12., Act::Url("steam://open/main".into())).alt = Act::Open(What::Menu(Menu::SteamProfile(u.id)));
    }
    if settings {
        a.cut_top(12.);
    } else {
        let mut head = a.cut_top(44.).inset(5., 4.);
        ui.icon_button(head.cut_right(32.), if st.swap_search { g::CLOSE } else { g::SEARCH }, tr("Search"), Act::SwapSearch);
        if st.swap_search {
            ui.field(head, Field::SwapSearch, tr("Search"), None, 13.);
        } else {
            let label = match st.swap_sort {
                2 => "A–Z",
                0 if !st.cfg.winutil.steam_order.is_empty() || !st.cfg.winutil.steam_stars.is_empty() => tr("Pinned"),
                _ => tr("Recent"),
            };
            let w = ui.p.measure(label, 13., 600) + 36.;
            let mut r = head.cut_left(w);
            ui.spot(r, label, 8., Act::Open(What::Menu(Menu::SteamSort))).alt = Act::WinUtil(16);
            ui.p.icon(g::DOWN, r.cut_right(21.), 10., c.dim);
            ui.text(label, r.inset(5., 0.), 13., 600, c.dim);
        }
    }
    let list = steam_list(st, settings);
    if list.is_empty() {
        ui.center(tr("Nothing found"), a.cut_top(52.), 13., 400, c.dim);
    }
    for u in list {
        let row = a.cut_top(60.);
        let mut t = row.inset(9., 0.);
        let name = account_name(u, st.cfg.winutil.private_logins);
        let star = st.cfg.winutil.steam_stars.contains(&u.id);
        let color = profile_color(u.id);
        let card = row.inset(0., 2.);
        ui.p.fill_gradient(card, 10., &[(0., color.alpha(0.36)), (1., color.alpha(0.07))], true);
        let menu = Act::Open(What::Menu(Menu::SteamProfile(u.id)));
        if settings {
            ui.spot(card, name, 10., Act::SteamRow(u.id)).alt = menu;
            if st.drop_row == Some(RowKey::Steam(u.id)) {
                ui.p.stroke(card.inset(1., 1.), 10., 2., c.accent);
            }
            ui.p.icon('\u{e700}', t.cut_right(30.), 14., c.dim);
            let mark = t.cut_right(38.).center(32., 32.);
            ui.p.icon(if star { '\u{e735}' } else { '\u{e734}' }, mark, 15., if star { c.warn } else { c.dim });
            ui.spot(mark, name, 8., Act::SteamStar(u.id)).role = Role::Toggle(star);
        } else {
            let action = if u.remembered { Act::Steam(u.id) } else { Act::Url("steam://open/main".into()) };
            let spot = ui.spot(row, name, 9., action);
            spot.alt = menu;
            spot.tip = (!st.cfg.winutil.private_logins).then(|| u.login.clone());
            ui.right(&last_seen(u.time), t.cut_right(44.), 12., 500, c.faint);
        }
        face(ui, u, t.cut_left(36.).center(36., 36.));
        t.cut_left(11.);
        let mut top = rect(t.x, t.cy() - 21., t.w, 22.);
        if star && !settings {
            let w = ui.p.measure(name, 15., 600).min(top.w - 20.);
            ui.p.icon('\u{e735}', rect(top.x + w + 4., top.y, 15., top.h), 11., rgb(0xffc654));
            top.w -= 20.;
        }
        if st.cfg.winutil.private_logins && u.remembered {
            top.y = t.cy() - 11.;
        }
        ui.text(name, top, 15., 600, c.text);
        if !st.cfg.winutil.private_logins || !u.remembered {
            ui.text(if !u.remembered { tr("Sign in to Steam first") } else { &u.login }, rect(t.x, t.cy() + 1., t.w, 20.), 13., 500, c.dim);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_paired_device_answers_a_click() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let (phones, mouse) = (Bluetooth { container: 1, audio: true, ..Default::default() }, Bluetooth { container: 2, ..Default::default() });
        assert!(matches!(device(&st, &phones), Some(Act::Device(1, true))));
        assert!(matches!(device(&st, &Bluetooth { connected: true, ..phones.clone() }), Some(Act::Device(_, false))));
        assert!(matches!(device(&st, &mouse), Some(Act::Url(u)) if u == DEVICES));
        let asked = |failed| vec![smooth_platform::net::Asked { device: 1, connect: true, failed }];
        st.net.asked = asked(false);
        assert!(device(&st, &phones).is_none() && device(&st, &mouse).is_some());
        st.net.asked = asked(true);
        assert!(matches!(device(&st, &phones), Some(Act::Device(_, true))));
    }
    #[test]
    fn separate_mixer_and_charge_targets() {
        use crate::ui::tests::{screen, state, Easel};
        let mut st = state();
        let ctx = screen(1080.);
        let easel = Easel::new();
        st.sound.quiet = Some(false);
        let out = easel.draw(&st, ctx, (304., 106.), |ui| body(ui, Quick::Mix));
        for mode in [false, true] {
            assert!(out.spots.iter().any(|b| matches!(b.act,Act::MixDrawer(m) if m==mode)));
        }
        assert!(out.spots.iter().any(|b| matches!(b.act, Act::Quiet(true))));
        let hit = |x, y| &out.spots.iter().rfind(|b| b.r.contains(x, y)).unwrap().act;
        assert!(matches!(hit(20., 25.), Act::Mute));
        assert!(matches!(hit(2., 2.), Act::MixDrawer(false)));
        assert!(matches!(hit(176., 25.), Act::Quiet(true)));
        assert!(matches!(hit(258., 27.), Act::MixDrawer(true)));
        st.mix_open = Some(false);
        st.sound.devices = ["a", "b"].map(|id| smooth_platform::audio::Device { id: id.into(), name: id.into(), ..Default::default() }).to_vec();
        let out = easel.draw(&st, ctx, (304., mix_height(&st)), |ui| body(ui, Quick::Mix));
        let rows: Vec<_> = out.spots.iter().filter(|b| matches!(b.act, Act::Endpoint(_))).collect();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].r.y >= 50. && rows[1].r.y > rows[0].r.y);
        st.receivers = ["left", "right", "third"].map(|id| winutil::Battery { id: id.into(), name: "Buds".into(), percent: Some(50), charging: false, icon: 'B' }).to_vec();
        let out = easel.draw(&st, ctx, (456., 146.), |ui| body(ui, Quick::Charge(None)));
        let cards: Vec<_> = out.spots.iter().filter(|b| matches!(b.act, Act::Open(What::Quick(Quick::Charge(Some(_)))))).collect();
        assert_eq!(cards.len(), 3);
        assert!(cards.windows(2).all(|p| p[0].r.y == p[1].r.y && p[0].r.x < p[1].r.x));
        for d in &st.receivers {
            assert!(out.spots.iter().any(|b| matches!(b.act,Act::Open(What::Quick(Quick::Charge(Some(k)))) if k==device_key(&d.id))));
        }
    }
    #[test]
    fn mixer_filters_and_pins() {
        let mut st = crate::ui::tests::state();
        st.sound.sessions = ["a", "b", "c"].map(|exe| smooth_platform::audio::Session { exe: exe.into(), volume: 0.6, muted: false, playing: exe != "b" }).to_vec();
        st.cfg.winutil.mixer_pins = vec!["b".into(), "c".into()];
        let order = |s: &State| mix_sessions(s).iter().map(|s| s.exe.clone()).collect::<Vec<_>>();
        assert_eq!(order(&st), ["b", "c", "a"]);
        st.cfg.winutil.playing_only = true;
        assert_eq!(order(&st), ["c", "a"]);
        st.mix_open = Some(false);
        st.sound.devices = ["a", "b"].map(|id| smooth_platform::audio::Device { id: id.into(), ..Default::default() }).to_vec();
        let full = mix_height(&st);
        st.cfg.winutil.mixer_hidden.push("a".into());
        assert_eq!(mix_height(&st), full - 38.);
        st.drawer_progress = 0.;
        assert_eq!(mix_height(&st), 146.);
    }
    #[test]
    fn private_account_and_charge() {
        let u = smooth_platform::swap::User { login: "private".into(), ..Default::default() };
        assert_eq!(account_name(&u, true), "Steam");
        assert_eq!(account_name(&u, false), "private");
        assert_eq!(last_charge(&[(1, 60, false), (2, 61, false)]), None);
        assert_eq!(last_charge(&[(1, 80, false), (2, 84, true), (3, 82, false)]), Some(2));
    }
    #[test]
    fn mixer_keeps_volume_and_tray_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let closed = size(&st, ctx, Quick::Main);
        st.mixer = true;
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 56.0);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 10];
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 560.0);
    }
    #[test]
    fn project_opens_the_windows_chooser_and_offers_display_settings() {
        use crate::ui::tests::{screen, state, Easel};
        let mut st = state();
        st.cfg.quick.tiles = vec![Tile::Project];
        let ctx = screen(1080.0);
        let out = Easel::new().draw(&st, ctx, size(&st, ctx, Quick::Main), |ui| draw(ui, Quick::Main));
        let spot = out.spots.iter().find(|s| s.label == tr("Project")).unwrap();
        assert!(matches!(spot.role, Role::Button));
        assert!(matches!(&spot.act, Act::Url(path) if path == &smooth_platform::util::system("DisplaySwitch.exe")));
        assert!(matches!(&spot.alt, Act::Url(url) if url == "ms-settings:display"));
    }
    #[test]
    fn every_tile_that_was_chosen_is_there_and_answers() {
        use crate::ui::tests::{screen, state, Easel};
        let easel = Easel::new();
        let mut st = state();
        st.battery = Some(smooth_platform::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: None });
        let ctx = screen(1080.0);
        for n in 0..=Tile::ALL.len() {
            st.cfg.quick.tiles = Tile::ALL[..n].to_vec();
            let (w, h) = size(&st, ctx, Quick::Main);
            let out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, Quick::Main));
            // Whatever is chosen, the last row ends where the panel does.
            assert_eq!(out.spots.iter().map(|s| s.r.bottom()).fold(0.0, f32::max), h - PAD);
            let slider = out.spots.iter().find(|s| matches!(s.act, Act::Slide(Slide::Volume))).unwrap().r;
            let above = out.spots.iter().filter(|s| s.r.bottom() <= slider.y && s.r.w > 100.0).count();
            let below = out.spots.iter().filter(|s| s.r.y >= slider.bottom() && s.r.h == SMALL.1).count();
            let wide = Tile::ALL[..n].iter().filter(|t| t.wide()).count();
            assert_eq!((above, below), (wide, n - wide));
        }
        // On a low screen they are in a list, and the row below stays in reach.
        let ctx = screen(420.0);
        let (w, h) = size(&st, ctx, Quick::Main);
        let out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, Quick::Main));
        assert_eq!(out.spots.last().unwrap().r.bottom(), h - PAD);
        let (area, whole) = out.body.unwrap();
        let list = easel.draw(&st, ctx, (area.w, whole), |ui| body(ui, Quick::Main));
        assert!(area.h < whole && list.spots.last().unwrap().r.bottom() == whole);
    }
}
