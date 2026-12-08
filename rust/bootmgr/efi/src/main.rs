//! Ghoul Cyber UEFI boot manager: draws the theme, lets the user pick a loader and chainloads it.
#![no_std]
#![no_main]

extern crate alloc;

mod img;
mod serial;
mod vars;
mod vol;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use bootmgr_core::boot::{self, Startup};
use bootmgr_core::conf::{ManualEntry, ThemeConf, resolve_path};
use bootmgr_core::gfx::{Assets, Canvas, Rgba, Scene, dirty_rects, draw_scene};
use bootmgr_core::layout::{self, Params, Rect};
use bootmgr_core::menu::{self, Action, Menu};
use bootmgr_core::screen;
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use img::Images;
use uefi::boot::{self as uboot, EventType, ScopedProtocol, TimerTrigger, Tpl};
use uefi::prelude::*;
use uefi::proto::console::gop::{BltOp, BltPixel, BltRegion, GraphicsOutput, Mode};
use uefi::proto::console::text::{Key, ScanCode};
use uefi::runtime::{self, ResetType};
use uefi::system;
use vol::Volume;

const FALLBACK_PATH: &str = "\\EFI\\BOOT\\BOOTX64.EFI";
const TICK_MS: u32 = 250;

struct BootEntry {
    label: String,
    vol: usize,
    path: String,
    options: String,
    /// Absolute path of the icon file on the theme volume.
    icon_file: String,
    icon: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Reboot,
    Shutdown,
    Firmware,
}

impl Tool {
    fn icon(self) -> &'static str {
        match self {
            Tool::Reboot => "tool_reboot",
            Tool::Shutdown => "tool_shutdown",
            Tool::Firmware => "tool_firmware",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Tool::Reboot => "Reboot",
            Tool::Shutdown => "Shutdown",
            Tool::Firmware => "Firmware setup",
        }
    }
}

fn open_gop() -> uefi::Result<ScopedProtocol<GraphicsOutput>> {
    let h = uboot::get_handle_for_protocol::<GraphicsOutput>()?;
    uboot::open_protocol_exclusive::<GraphicsOutput>(h)
}

/// Blits the part `r` of the finished picture (the whole frame buffer has stride `w`).
fn present(gop: &mut GraphicsOutput, frame: &[u32], w: usize, h: usize, r: Rect) {
    let x0 = r.x.max(0) as usize;
    let y0 = r.y.max(0) as usize;
    let x1 = ((i64::from(r.x) + i64::from(r.w)).max(0) as usize).min(w);
    let y1 = ((i64::from(r.y) + i64::from(r.h)).max(0) as usize).min(h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    // SAFETY: `BltPixel` is `repr(C)` with four `u8` fields (BGRX, 4 bytes, align 1); a `u32`
    // `0x00RRGGBB` has exactly that byte order on little-endian x86, and `u32` is at least as
    // aligned, so the reinterpreted slice covers the same memory.
    let px = unsafe { core::slice::from_raw_parts(frame.as_ptr().cast::<BltPixel>(), frame.len()) };
    let src = if (x0, y0, x1, y1) == (0, 0, w, h) {
        BltRegion::Full
    } else {
        BltRegion::SubRectangle {
            coords: (x0, y0),
            px_stride: w,
        }
    };
    if let Err(e) = gop.blt(BltOp::BufferToVideo {
        buffer: px,
        src,
        dest: (x0, y0),
        dims: (x1 - x0, y1 - y0),
    }) {
        log::error!("blt failed: {e:?}");
    }
}

fn map_key(k: Key) -> menu::Key {
    match k {
        Key::Special(ScanCode::LEFT) => menu::Key::Left,
        Key::Special(ScanCode::RIGHT) => menu::Key::Right,
        Key::Special(ScanCode::UP) => menu::Key::Up,
        Key::Special(ScanCode::DOWN) => menu::Key::Down,
        Key::Special(ScanCode::ESCAPE) => menu::Key::Escape,
        Key::Printable(c) if u16::from(c) == 0x0D => menu::Key::Enter,
        _ => menu::Key::Other,
    }
}

/// True when a key is waiting in the input buffer (it is consumed).
fn key_pending() -> bool {
    matches!(system::with_stdin(|i| i.read_key()), Ok(Some(_)))
}

/// Loads and starts the entry; its label is saved as "last boot" once it is loaded and right
/// before it starts (a loader that takes over never returns), and the old value comes back when
/// the launch fails. The caller must not hold the GOP.
fn launch(e: &BootEntry, vols: &[Volume]) -> Result<(), String> {
    let previous = vars::last_boot();
    log::info!("chainload {:?} {} options {:?}", e.label, e.path, e.options);
    let r = vol::chainload(&vols[e.vol], &e.label, &e.path, &e.options, || {
        vars::remember_boot(&e.label)
    });
    match &r {
        Ok(()) => log::info!("{:?} returned to the menu", e.label),
        Err(m) => {
            log::error!("load failed: {m}");
            vars::restore_boot(previous.as_deref());
        }
    }
    r
}

/// A fatal error (a panic, which includes a failed allocation) must not shut the machine down:
/// leave the image with an error status so the firmware goes on with its next boot option.
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    // A panic while handling a panic (the exit call itself failing) must not recurse.
    static PANICKING: AtomicBool = AtomicBool::new(false);
    if !PANICKING.swap(true, Ordering::SeqCst) {
        log::error!("[PANIC]: {info}");
        log::error!("returning to the firmware");
        // SAFETY: nothing of ours needs cleaning up before the image ends (no exit data, the
        // firmware frees the image); events and protocols we still hold are reclaimed with it.
        let _ = unsafe {
            uboot::exit(
                uboot::image_handle(),
                Status::ABORTED,
                0,
                core::ptr::null_mut(),
            )
        };
    }
    // Only reached when the firmware refuses to let the image exit.
    loop {
        core::hint::spin_loop();
    }
}

/// Opens the graphics output and switches to the mode that fits the theme best.
fn open_screen(
    theme_res: (usize, usize),
) -> Result<(ScopedProtocol<GraphicsOutput>, Mode), String> {
    let mut gop = open_gop().map_err(|e| format!("no graphics output: {:?}", e.status()))?;
    let modes: Vec<Mode> = gop.modes().collect();
    let res: Vec<(usize, usize)> = modes.iter().map(|m| m.info().resolution()).collect();
    log::info!("gop modes {res:?}");
    let mode = *screen::pick_mode(&res, theme_res)
        .and_then(|i| modes.get(i))
        .ok_or("no graphics mode")?;
    if gop.current_mode_info().resolution() != mode.info().resolution() {
        gop.set_mode(&mode)
            .map_err(|e| format!("set_mode failed: {:?}", e.status()))?;
    }
    Ok((gop, mode))
}

/// The key event and the periodic timer the menu loops wait on.
fn menu_events() -> Result<[uefi::Event; 2], String> {
    let key_event = system::with_stdin(|i| i.wait_for_key_event())
        .map_err(|e| format!("no key event: {:?}", e.status()))?;
    // SAFETY: no notify function is registered, so there is no callback that could outlive us;
    // the event is closed by the caller before returning.
    let timer = unsafe { uboot::create_event(EventType::TIMER, Tpl::CALLBACK, None, None) }
        .map_err(|e| format!("timer: {:?}", e.status()))?;
    uboot::set_timer(
        &timer,
        TimerTrigger::Periodic(Duration::from_millis(u64::from(TICK_MS))),
    )
    .map_err(|e| format!("set_timer: {:?}", e.status()))?;
    Ok([key_event, timer])
}

/// Menu for a machine without usable graphics, on the text console: numbered list, countdown to
/// the default, Up/Down + Enter, a digit boots that entry, Esc returns to the firmware.
fn text_menu(
    entries: &[BootEntry],
    vols: &[Volume],
    def: usize,
    timeout: i32,
    mut status: Option<String>,
) -> Result<Status, String> {
    let mut menu = Menu::new(entries.len(), 0, def, timeout);
    let events = menu_events()?;
    let mut shown = None;
    let mut first = true;
    let result = 'outer: loop {
        let sel = menu.selected().map(|s| s.1);
        let secs = menu.countdown_secs();
        if shown != Some((sel, secs, status.clone())) {
            shown = Some((sel, secs, status.clone()));
            system::with_stdout(|o| {
                let _ = o.clear();
                for (i, e) in entries.iter().enumerate() {
                    let mark = if sel == Some(i) { '>' } else { ' ' };
                    let _ = writeln!(o, "{mark} {}. {}", i + 1, e.label);
                }
                if entries.is_empty() {
                    let _ = writeln!(o, "No boot entries found");
                }
                let _ = writeln!(
                    o,
                    "\nUp/Down: select  Enter: boot  1-9: boot entry  Esc: exit"
                );
                if let Some(s) = secs {
                    let _ = writeln!(o, "Booting in {s} s (press a key to stop)");
                }
                if let Some(m) = &status {
                    let _ = writeln!(o, "{m}");
                }
            });
            if first {
                first = false;
                log::info!("MENU READY (text console)");
            }
            log::info!("drawn selection {sel:?} status {status:?} countdown {secs:?}");
        }
        let action = loop {
            match uboot::wait_for_event(&events) {
                Ok(1) => {
                    let a = menu.tick(TICK_MS);
                    if a != Action::None || menu.countdown_secs() != secs {
                        break a;
                    }
                }
                Ok(_) => {
                    let mut act = Action::None;
                    while let Ok(Some(k)) = system::with_stdin(|i| i.read_key()) {
                        if menu.countdown_secs().is_some() {
                            log::info!("countdown cancelled by a key");
                        }
                        status = None;
                        act = match k {
                            Key::Printable(c) => {
                                match menu::digit_entry(char::from(c), entries.len()) {
                                    Some(i) => Action::Boot(i),
                                    None => menu.key(menu::text_nav(map_key(k))),
                                }
                            }
                            _ => menu.key(menu::text_nav(map_key(k))),
                        };
                        if act != Action::None {
                            break;
                        }
                    }
                    break act;
                }
                Err(e) => break 'outer Err(format!("wait_for_event failed: {e:?}")),
            }
        };
        match action {
            Action::Boot(i) => {
                menu.cancel_countdown();
                status = launch(&entries[i], vols).err();
                shown = None;
            }
            Action::Exit => break Ok(Status::SUCCESS),
            Action::None | Action::Tool(_) => {}
        }
    };
    let [_, timer] = events;
    let _ = uboot::close_event(timer);
    result
}

fn run() -> Result<Status, String> {
    vars::log_secure_boot();
    let (own_handle, own_path) = vol::own_location().ok_or("cannot locate own image")?;
    let own_path = own_path.unwrap_or_else(|| FALLBACK_PATH.to_string());
    let own_dir = own_path
        .rsplit_once('\\')
        .map_or("\\", |(d, _)| if d.is_empty() { "\\" } else { d })
        .to_string();
    log::info!("image {own_path}, dir {own_dir}");
    // Self-test build only (`cargo xtask proof`): a failed allocation, to show the panic handler
    // hands control back to the firmware.
    #[cfg(feature = "panic-selftest")]
    core::hint::black_box(Vec::<u8>::with_capacity(1 << 40));

    // theme.conf
    let conf_path = resolve_path(&own_dir, "theme.conf");
    let conf_bytes = vol::with_fs(own_handle, |fs| vol::read(fs, &conf_path)).flatten();
    let conf = match conf_bytes {
        Some(b) => ThemeConf::parse(&String::from_utf8_lossy(&b)),
        None => {
            log::warn!("{conf_path} not found, using defaults");
            ThemeConf::default()
        }
    };

    // Volumes and entries.
    let vols = vol::volumes();
    let own_vol = vols.iter().position(|v| v.handle == own_handle);
    log::info!("{} volume(s), own = {own_vol:?}", vols.len());
    for (i, v) in vols.iter().enumerate() {
        log::info!("volume {i}: guid {:?} label {:?}", v.guid, v.label);
    }
    let mut entries: Vec<BootEntry> = Vec::new();
    let icons_dir = resolve_path(&own_dir, &conf.icons_dir);
    for m in conf.entries.iter().filter(|m| !m.disabled) {
        if let Some(e) = manual_entry(m, &vols, own_vol, &own_dir, &icons_dir) {
            entries.push(e);
        }
    }
    for c in vol::scan(&vols, own_vol.map(|v| (v, own_path.as_str()))) {
        if !entries
            .iter()
            .any(|e| e.vol == c.volume && e.path.eq_ignore_ascii_case(&c.path))
        {
            let icon_file = format!("{icons_dir}\\{}.png", c.icon);
            entries.push(BootEntry {
                label: c.label,
                vol: c.volume,
                path: c.path,
                options: String::new(),
                icon_file,
                icon: None,
            });
        }
    }
    for (i, e) in entries.iter().enumerate() {
        log::info!(
            "entry {i}: {:?} volume {} {} icon {}",
            e.label,
            e.vol,
            e.path,
            e.icon_file
        );
    }
    log::info!(
        "{} boot entr{}",
        entries.len(),
        if entries.len() == 1 { "y" } else { "ies" }
    );

    let mut tools = vec![Tool::Reboot, Tool::Shutdown];
    if vars::firmware_setup_supported() {
        tools.push(Tool::Firmware);
    } else {
        log::info!("firmware setup not supported, tool hidden");
    }

    // Default entry and what to do first.
    let last = vars::last_boot();
    let labels: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
    let def = menu::default_index(conf.default_selection.as_deref(), &labels, last.as_deref());
    log::info!(
        "default entry {def}, timeout {}, last boot {last:?}, default_selection {:?}",
        conf.timeout,
        conf.default_selection
    );
    let mut status: Option<String> = None;
    let timeout = match boot::startup(conf.timeout, key_pending(), !entries.is_empty()) {
        Startup::BootDefault => {
            log::info!("timeout -1: no key pressed, booting the default entry now");
            if let Err(m) = launch(&entries[def], &vols) {
                status = Some(m);
            }
            0
        }
        Startup::Menu { timeout } => {
            if conf.timeout < 0 {
                log::info!("timeout -1: key pressed (or nothing to boot), showing the menu");
            }
            timeout
        }
    };

    // Screen: the mode closest to what the theme was made for; a smaller screen shrinks the whole
    // theme by an integer factor, a bigger one centers it.
    let at = |p: &Option<String>| p.as_ref().map(|p| resolve_path(&own_dir, p));
    let bg_path = at(&conf.banner);
    let bg_bytes = bg_path
        .as_ref()
        .and_then(|p| vol::with_fs(own_handle, |fs| vol::read(fs, p)).flatten());
    let theme_res = conf
        .resolution
        .map(|(w, h)| (w as usize, h as usize))
        .or_else(|| bg_bytes.as_deref().and_then(img::size))
        .unwrap_or((1920, 1080));
    let (gop, mode) = match open_screen(theme_res) {
        Ok(screen) => screen,
        Err(m) => {
            // Never give up on booting: no usable graphics means a plain text menu.
            log::warn!("no usable graphics ({m}), text menu");
            return text_menu(&entries, &vols, def, timeout, status);
        }
    };
    let (w, h) = gop.current_mode_info().resolution();
    let k = screen::integer_scale(theme_res, (w, h));
    log::info!("screen {w}x{h}, theme {theme_res:?}, shrink x{k}");
    serial::lap("gop set");

    // Images (all from the volume this image was started from).
    let mut images = Images::new(k);
    let loaded = vol::with_fs(own_handle, |fs| {
        let sel_big = at(&conf.selection_big).and_then(|p| images.load(fs, &p));
        let sel_small = at(&conf.selection_small).and_then(|p| images.load(fs, &p));
        let unknown = images.load(fs, &format!("{icons_dir}\\os_unknown.png"));
        for e in &mut entries {
            e.icon = images.load(fs, &e.icon_file).or(unknown);
        }
        let tool_icons: Vec<Option<usize>> = tools
            .iter()
            .map(|t| images.load(fs, &format!("{icons_dir}\\{}.png", t.icon())))
            .collect();
        (sel_big, sel_small, tool_icons)
    });
    let (sel_big, sel_small, tool_icon_idx) = loaded.ok_or("cannot open own volume")?;
    let bg = match (&bg_path, &bg_bytes) {
        (Some(p), Some(b)) => img::from_bytes(p, b, k),
        _ => None,
    };
    drop(bg_bytes);
    log::info!("{} image(s) decoded", images.count());

    // Background centered; black around it when the sizes differ. Dropped once composed.
    let mut base = vec![0u32; w * h];
    if let Some(b) = &bg {
        Canvas::new(w, h, &mut base).blit(
            &b.rgba(),
            (w as i32 - b.w as i32).div_euclid(2),
            (h as i32 - b.h as i32).div_euclid(2),
        );
    }
    drop(bg);
    let mut frame = vec![0u32; w * h];
    serial::lap("compose background");

    let entry_icons: Vec<Option<Rgba>> = entries.iter().map(|e| images.get(e.icon)).collect();
    let tool_icons: Vec<Option<Rgba>> = tool_icon_idx.iter().map(|&i| images.get(i)).collect();
    let entry_labels: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
    let tool_labels: Vec<&str> = tools.iter().map(|t| t.label()).collect();
    let assets = Assets {
        entry_icons: &entry_icons,
        tool_icons: &tool_icons,
        entry_labels: &entry_labels,
        tool_labels: &tool_labels,
        sel_big: images.get(sel_big),
        sel_small: images.get(sel_small),
    };
    let dims = |i: Option<Rgba>, d: u32| i.map_or((d, d), |i| (i.w as u32, i.h as u32));
    let big = (conf.big_icon_size / k as u32).max(8);
    let small = (conf.small_icon_size / k as u32).max(4);
    let notice = entries
        .is_empty()
        .then(|| String::from("No boot entries found"));

    let mut menu = Menu::new(entries.len(), tools.len(), def, timeout);

    let events = menu_events()?;

    let mut gop = Some(gop);
    let mut shown: Option<Scene> = None;
    let mut first = true;
    let result = 'outer: loop {
        let g = gop.as_mut().ok_or("graphics output lost")?;
        let layout = layout::compute(&Params {
            screen: (w as u32, h as u32),
            big,
            small,
            sel_big: dims(assets.sel_big, big + big / 8),
            sel_small: dims(assets.sel_small, small + small / 8),
            n_entries: entries.len(),
            n_tools: tools.len(),
            selected: menu.selected(),
        });
        let scene = Scene {
            w,
            h,
            layout,
            selected: menu.selected(),
            status: status.clone().or_else(|| notice.clone()),
            countdown: menu.countdown_secs(),
        };
        let rects = match &shown {
            None => vec![scene.full()],
            Some(old) => dirty_rects(old, &scene),
        };
        if !rects.is_empty() {
            serial::lap("(wait)");
            let mut canvas = Canvas::new(w, h, &mut frame);
            for r in &rects {
                draw_scene(&mut canvas, &base, &scene, &assets, *r);
            }
            serial::lap("compose");
            for r in &rects {
                present(g, &frame, w, h, *r);
            }
            let px: u64 = rects.iter().map(|r| u64::from(r.w) * u64::from(r.h)).sum();
            serial::lap(&format!("present {} rect(s), {px} px", rects.len()));
            if first {
                first = false;
                log::info!("MENU READY");
            }
            log::info!(
                "drawn selection {:?} status {:?} countdown {:?}",
                scene.selected,
                scene.status,
                scene.countdown
            );
            shown = Some(scene);
        }

        // Wait until something changes the picture or asks for an action.
        let mut last_secs = menu.countdown_secs();
        let action = loop {
            match uboot::wait_for_event(&events) {
                Ok(1) => {
                    let a = menu.tick(TICK_MS);
                    if a != Action::None || menu.countdown_secs() != last_secs {
                        break a;
                    }
                    last_secs = menu.countdown_secs();
                }
                Ok(_) => {
                    let mut act = Action::None;
                    while let Ok(Some(k)) = system::with_stdin(|i| i.read_key()) {
                        if menu.countdown_secs().is_some() {
                            log::info!("countdown cancelled by a key");
                        }
                        status = None;
                        act = menu.key(map_key(k));
                        if act != Action::None {
                            break;
                        }
                    }
                    break act;
                }
                Err(e) => break 'outer Err(format!("wait_for_event failed: {e:?}")),
            }
        };

        match action {
            Action::None => {}
            Action::Exit => break Ok(Status::SUCCESS),
            Action::Tool(i) => {
                log::info!("tool: {}", tools[i].label());
                status = Some(match tools[i] {
                    Tool::Reboot => {
                        runtime::reset(ResetType::COLD, Status::SUCCESS, None);
                        String::from("Reset returned: firmware ignored the request")
                    }
                    Tool::Shutdown => {
                        runtime::reset(ResetType::SHUTDOWN, Status::SUCCESS, None);
                        String::from("Shutdown returned: firmware ignored the request")
                    }
                    Tool::Firmware => vars::reboot_to_firmware(),
                });
            }
            Action::Boot(i) => {
                menu.cancel_countdown();
                // The graphics protocol is closed while the child runs and reopened afterwards;
                // whatever the child drew is gone, so the next picture is a full redraw.
                drop(gop.take());
                shown = None;
                status = launch(&entries[i], &vols).err();
                let mut g = match open_gop() {
                    Ok(g) => g,
                    Err(e) => break Err(format!("graphics output lost: {:?}", e.status())),
                };
                if g.current_mode_info().resolution() != (w, h) {
                    let _ = g.set_mode(&mode);
                }
                gop = Some(g);
            }
        }
    };
    let [_, timer] = events;
    let _ = uboot::close_event(timer);
    result
}

/// `os_<name>` for a loader path such as `\EFI\ubuntu\grubx64.efi`.
fn auto_icon_stem(path: &str) -> String {
    let mut parts = path.trim_start_matches('\\').split('\\');
    let dir = match (parts.next(), parts.next()) {
        (Some(efi), Some(d)) if efi.eq_ignore_ascii_case("EFI") && parts.next().is_some() => d,
        _ => "unknown",
    };
    if dir.eq_ignore_ascii_case("BOOT") {
        String::from("os_unknown")
    } else {
        menu::icon_name(dir)
    }
}

/// A `menuentry` of the config. It is kept even when its loader file is missing: the failure then
/// shows on the status line when it is chosen instead of the entry silently vanishing.
fn manual_entry(
    m: &ManualEntry,
    vols: &[Volume],
    own_vol: Option<usize>,
    own_dir: &str,
    icons_dir: &str,
) -> Option<BootEntry> {
    let vi = match &m.volume {
        None => own_vol,
        Some(id) => vol::find_volume(vols, id),
    };
    let Some(vi) = vi else {
        log::warn!(
            "entry {:?}: volume {:?} not found, skipped",
            m.label,
            m.volume
        );
        return None;
    };
    let mut path = m.loader.replace('/', "\\");
    if !path.starts_with('\\') {
        path.insert(0, '\\');
    }
    if !vol::with_fs(vols[vi].handle, |fs| vol::exists(fs, &path)).unwrap_or(false) {
        log::warn!(
            "entry {:?}: loader {path} not found on volume {vi}",
            m.label
        );
    }
    let icon_file = match &m.icon {
        Some(i) => resolve_path(own_dir, i),
        None => format!("{icons_dir}\\{}.png", auto_icon_stem(&path)),
    };
    Some(BootEntry {
        label: m.label.clone(),
        vol: vi,
        path,
        options: m.options.clone(),
        icon_file,
        icon: None,
    })
}

#[entry]
fn efi_main() -> Status {
    serial::init();
    log::info!("BOOTMGR START");
    // The firmware resets the machine after 5 minutes otherwise.
    let _ = uboot::set_watchdog_timer(0, 0x10000, None);
    match run() {
        Ok(s) => {
            log::info!("exit to firmware: {s:?}");
            s
        }
        Err(m) => {
            log::error!("fatal: {m}");
            Status::ABORTED
        }
    }
}
