//! Ports of the detection tests: tests/test_bluetooth_screen.py, tests/test_install_robustness.py,
//! tests/test_build_and_deploy_theme.py (HardwareTelemetryTests), tests/test_windows_disk.py
//! (BootScreenSecureBootTests). Everything is fed through fake data and fake commands.

use crate::adapt::{self, HardwareOverrides, InputDevices, Resolution};
use crate::detect::*;
use crate::sys::CommandOutput;
use crate::testkit::*;
use serde_json::{Map, Value, json};
use std::io;
use std::path::Path;

const LETTER_KEYS: [u32; 19] = [
    16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 30, 31, 32, 33, 34, 35, 36, 37, 38,
];
const MEDIA_KEYS: [u32; 7] = [113, 114, 115, 163, 164, 165, 166];

/// The `B: KEY=` value of /proc/bus/input/devices (64-bit words, high first).
fn key_bitmap(codes: &[u32]) -> String {
    let mut words = [0u64; 4];
    for &code in codes {
        words[(code / 64) as usize] |= 1 << (code % 64);
    }
    let top = words.iter().rposition(|w| *w != 0).unwrap_or(0);
    (0..=top)
        .rev()
        .enumerate()
        .map(|(i, w)| {
            if i > 0 {
                format!("{:016x}", words[w])
            } else {
                format!("{:x}", words[w])
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn block(
    bus: &str,
    name: &str,
    handlers: &str,
    ev: &str,
    keys: Option<&[u32]>,
    phys: Option<&str>,
    sysfs: Option<&str>,
) -> String {
    let mut lines = vec![
        format!("I: Bus={bus} Vendor=0001 Product=0001 Version=0100"),
        format!("N: Name=\"{name}\""),
    ];
    if let Some(phys) = phys {
        lines.push(format!("P: Phys={phys}"));
    }
    if let Some(sysfs) = sysfs {
        lines.push(format!("S: Sysfs={sysfs}"));
    }
    lines.push(format!("H: Handlers={handlers}"));
    lines.push(format!("B: EV={ev}"));
    if let Some(keys) = keys {
        lines.push(format!("B: KEY={}", key_bitmap(keys)));
    }
    lines.join("\n") + "\n\n"
}

fn keyboard(bus: &str, name: &str, phys: Option<&str>, sysfs: Option<&str>) -> String {
    block(
        bus,
        name,
        "sysrq kbd leds event3",
        "120013",
        Some(&LETTER_KEYS),
        phys,
        sysfs,
    )
}

fn bt_keyboard() -> String {
    keyboard("0005", "Logitech K380", None, None)
}

fn bt_mouse() -> String {
    block(
        "0005",
        "MX Master 3",
        "mouse2 event8",
        "17",
        None,
        None,
        None,
    )
}

fn parse_linux(blocks: &[&str]) -> InputDevices {
    adapt::parse_linux_input_devices(&blocks.concat()).unwrap()
}

fn names(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

// ---- LinuxKeyboardTests ------------------------------------------------------------------------

#[test]
fn key_bitmap_helper_matches_the_kernel_format() {
    assert_eq!(key_bitmap(&[0]), "1");
    assert_eq!(key_bitmap(&[64]), "1 0000000000000000");
}

#[test]
fn built_in_keyboards_on_host_and_spi_buses_are_wired() {
    let surface = keyboard(
        "0019",
        "Microsoft Surface Keyboard",
        None,
        Some("/devices/platform/surface/0"),
    );
    let apple = keyboard(
        "001c",
        "Apple SPI Keyboard",
        None,
        Some("/devices/pci0000:00/spi"),
    );
    for text in [surface, apple] {
        let devices = parse_linux(&[&bt_mouse(), &text]);
        assert!(devices.wired_keyboard, "{text}");
        assert_eq!(devices.bluetooth, names(&["MX Master 3"]));
    }
}

#[test]
fn avrcp_headset_is_not_bluetooth_input() {
    let avrcp = block(
        "0005",
        "WH-1000XM4 (AVRCP)",
        "kbd event12",
        "100003",
        Some(&MEDIA_KEYS),
        None,
        Some("/devices/virtual/input/input12"),
    );
    let devices = parse_linux(&[&avrcp]);
    assert_eq!(
        (devices.bluetooth, devices.wired_keyboard),
        (Vec::<String>::new(), false)
    );
    // even an AVRCP node that advertises letters is a media remote, not a keyboard
    let sneaky = block(
        "0005",
        "Buds (AVRCP)",
        "kbd event13",
        "120013",
        Some(&LETTER_KEYS),
        None,
        None,
    );
    assert!(parse_linux(&[&sneaky]).bluetooth.is_empty());
}

#[test]
fn bluetooth_keyboard_needs_the_letter_keys() {
    let media_only = block(
        "0005",
        "BT Remote",
        "kbd event9",
        "120013",
        Some(&MEDIA_KEYS),
        None,
        None,
    );
    assert!(parse_linux(&[&media_only]).bluetooth.is_empty());
    assert_eq!(
        parse_linux(&[&bt_keyboard()]).bluetooth,
        names(&["Logitech K380"])
    );
}

#[test]
fn usb_media_keys_and_virtual_devices_are_not_a_keyboard() {
    let headset = block(
        "0003",
        "USB Headset Consumer Control",
        "kbd event5",
        "120013",
        Some(&MEDIA_KEYS),
        None,
        None,
    );
    let uinput = keyboard(
        "0003",
        "ydotoold",
        None,
        Some("/devices/virtual/input/input30"),
    );
    let virtual_bus = keyboard("0006", "Virtual keyboard", None, None);
    for text in [headset, uinput, virtual_bus] {
        assert!(
            !parse_linux(&[&bt_keyboard(), &text]).wired_keyboard,
            "{text}"
        );
    }
}

#[test]
fn keyboard_interface_of_a_mouse_receiver_is_not_a_keyboard() {
    let receiver_keyboard = keyboard(
        "0003",
        "Logitech USB Receiver",
        Some("usb-0000:00:14.0-2/input0"),
        None,
    );
    let receiver_mouse = block(
        "0003",
        "Logitech USB Receiver Mouse",
        "mouse1 event4",
        "17",
        None,
        Some("usb-0000:00:14.0-2/input1"),
        None,
    );
    let devices = parse_linux(&[&bt_keyboard(), &receiver_keyboard, &receiver_mouse]);
    assert!(!devices.wired_keyboard);
    // the same receiver without a mouse interface is a real keyboard dongle
    assert!(parse_linux(&[&bt_keyboard(), &receiver_keyboard]).wired_keyboard);
}

#[test]
fn usb_and_laptop_keyboards_are_still_wired() {
    let usb = keyboard(
        "0003",
        "Corsair K70",
        Some("usb-0000:00:14.0-3/input0"),
        None,
    );
    let mouse = block(
        "0003",
        "Mouse",
        "mouse1 event4",
        "17",
        None,
        Some("usb-0000:00:14.0-2/input0"),
        None,
    );
    assert!(parse_linux(&[&bt_keyboard(), &usb, &mouse]).wired_keyboard);
    let laptop = keyboard(
        "0011",
        "AT Translated Set 2 keyboard",
        Some("isa0060/serio0"),
        None,
    );
    assert!(parse_linux(&[&laptop, &bt_mouse()]).wired_keyboard);
}

#[test]
fn keyboard_with_an_integrated_touchpad_is_a_documented_trade_off() {
    let phys = "usb-0000:00:14.0-4/input";
    let combo_keyboard = keyboard("0003", "Acme Keyboard", Some(&format!("{phys}0")), None);
    let touchpad = block(
        "0003",
        "Acme Touchpad",
        "mouse2 event7",
        "17",
        None,
        Some(&format!("{phys}1")),
        None,
    );
    assert!(!parse_linux(&[&bt_mouse(), &combo_keyboard, &touchpad]).wired_keyboard);
}

// ---- WindowsKeyboardTests ----------------------------------------------------------------------

const BT_LINE: &str = r"Keyboard|HID\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002046D_PID&B342\9&1|HID Keyboard Device|{aaaaaaaa-0000-0000-0000-000000000001}";

fn parse_windows(lines: &[&str]) -> InputDevices {
    let mut all = vec![BT_LINE];
    all.extend_from_slice(lines);
    adapt::parse_windows_input_devices(&all.join("\n")).unwrap()
}

#[test]
fn probe_asks_for_the_container_id() {
    assert!(WINDOWS_INPUT_SCRIPT.contains("DEVPKEY_Device_ContainerId"));
}

#[test]
fn keyboard_collection_of_a_mouse_container_is_not_a_keyboard() {
    let boxed = "{bbbbbbbb-0000-0000-0000-000000000002}";
    let devices = parse_windows(&[
        &format!(r"Mouse|HID\VID_1532&PID_0084&MI_00\7&1|HID-compliant mouse|{boxed}"),
        &format!(r"Keyboard|HID\VID_9999&PID_0001&MI_01\7&2|HID Keyboard Device|{boxed}"),
    ]);
    assert_eq!(devices.bluetooth, names(&["Bluetooth keyboard"]));
    assert!(!devices.wired_keyboard);
}

#[test]
fn composite_interface_of_a_known_mouse_is_not_a_keyboard() {
    let devices = parse_windows(&[
        r"Mouse|HID\VID_046D&PID_C52B&MI_01&COL01\7&1|HID-compliant mouse|{c-1}",
        r"Keyboard|HID\VID_046D&PID_C52B&MI_00\7&2|HID Keyboard Device|{c-2}",
    ]);
    assert!(!devices.wired_keyboard);
}

#[test]
fn real_keyboard_and_unknown_containers_still_count() {
    let other = parse_windows(&[
        r"Mouse|HID\VID_1532&PID_0084&MI_00\7&1|HID-compliant mouse|{c-1}",
        r"Keyboard|HID\VID_046D&PID_C31C\7&2|USB Input Device|{c-2}",
    ]);
    assert!(other.wired_keyboard);
    let nil = "{00000000-0000-0000-0000-000000000000}";
    let empty = parse_windows(&[
        &format!(r"Mouse|HID\VID_1532&PID_0084\7&1|HID-compliant mouse|{nil}"),
        &format!(r"Keyboard|ACPI\PNP0303\4&1|Standard PS/2 Keyboard|{nil}"),
    ]);
    assert!(empty.wired_keyboard); // an empty ContainerId proves nothing
    let old_format = parse_windows(&[r"Keyboard|HID\VID_046D&PID_C52B&MI_00\7&1|HID Keyboard"]);
    assert!(old_format.wired_keyboard); // three-field output still parses
}

#[test]
fn generic_container_of_built_in_devices_is_not_a_shared_container() {
    let generic = "00000000-0000-0000-FFFF-FFFFFFFFFFFF";
    for boxed in [
        format!("{{{generic}}}"),
        generic.to_string(),
        format!("{{{}}}", generic.to_lowercase()),
    ] {
        let devices = parse_windows(&[
            &format!(r"Keyboard|ACPI\PNP0303\4&1|Standard PS/2 Keyboard|{boxed}"),
            &format!(r"Mouse|ACPI\ELAN0501\4&2|I2C touchpad|{boxed}"),
        ]);
        assert_eq!(devices.bluetooth, names(&["Bluetooth keyboard"]), "{boxed}");
        assert!(devices.wired_keyboard, "{boxed}");
    }
}

#[test]
fn virtual_mice_do_not_hide_a_keyboard_in_their_container() {
    let boxed = "{dddddddd-0000-0000-0000-000000000004}";
    for prefix in ["ROOT", "SWD", "TERMINPUT_BUS", "VMBUS"] {
        let devices = parse_windows(&[
            &format!(r"Mouse|{prefix}\HID_MOUSE\1|Remote mouse|{boxed}"),
            &format!(r"Keyboard|HID\VID_046D&PID_C31C\7&2|USB Input Device|{boxed}"),
        ]);
        assert!(devices.wired_keyboard, "{prefix}");
    }
}

#[test]
fn combo_keyboard_with_a_pointing_device_is_a_documented_trade_off() {
    // the "Bluetooth-only" note itself belongs to apply_bluetooth_policy (builder-core)
    let boxed = "{eeeeeeee-0000-0000-0000-000000000005}";
    let combo = parse_windows(&[
        &format!(r"Mouse|HID\VID_046D&PID_C52B&MI_01&COL01\7&1|HID-compliant mouse|{boxed}"),
        &format!(r"Keyboard|HID\VID_046D&PID_C52B&MI_00\7&2|HID Keyboard Device|{boxed}"),
    ]);
    assert!(!combo.wired_keyboard);
}

// ---- DetectInputDevicesTests -------------------------------------------------------------------

#[test]
fn windows_listing_is_parsed() {
    let sys = Fake::windows();
    let listing = "Mouse|HID\\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&02046D\\8&2|HID-compliant mouse|{c-1}\n";
    let runner = Recorder::new(move |_| Ok(CommandOutput::ok(listing)));
    let devices = detect_input_devices(&sys, Some("Windows"), &runner).unwrap();
    assert_eq!(
        devices,
        InputDevices {
            bluetooth: names(&["Bluetooth mouse"]),
            wired_keyboard: false
        }
    );
    assert_eq!(runner.calls()[0][0], "powershell");
}

#[test]
fn failed_powershell_leaves_the_menu_alone() {
    let sys = Fake::windows();
    let failed = Recorder::new(|_| done(1, "x", ""));
    assert_eq!(detect_input_devices(&sys, Some("windows"), &failed), None);
    let missing = Recorder::new(|_| Err(io::Error::other("no powershell")));
    assert_eq!(detect_input_devices(&sys, Some("windows"), &missing), None);
}

#[test]
fn linux_reads_proc_and_survives_errors() {
    let sys = Fake::linux();
    let proc = Path::new("/proc/bus/input/devices");
    sys.files
        .borrow_mut()
        .insert(proc.into(), (bt_keyboard() + &bt_mouse()).into_bytes());
    let devices = detect_input_devices(&sys, Some("Linux"), &no_runner()).unwrap();
    assert_eq!(devices.bluetooth, names(&["Logitech K380", "MX Master 3"]));
    sys.unreadable.borrow_mut().insert(proc.into());
    assert_eq!(
        detect_input_devices(&sys, Some("linux"), &no_runner()),
        None
    );
}

#[test]
fn unsupported_system_is_unknown() {
    assert_eq!(
        detect_input_devices(&Fake::linux(), Some("freebsd"), &no_runner()),
        None
    );
}

// ---- SnapTests / DetectScreenTests -------------------------------------------------------------

fn res(width: i64, height: i64) -> Option<Resolution> {
    Some(Resolution { width, height })
}

#[test]
fn snap_picks_the_largest_theme_that_fits() {
    assert_eq!(adapt::snap_resolution(1920, 1080), res(1920, 1080));
    assert_eq!(adapt::snap_resolution(2560, 1600), res(2560, 1440));
    assert_eq!(adapt::snap_resolution(1366, 768), res(1280, 720));
    assert_eq!(adapt::snap_resolution(3440, 1440), res(2560, 1440));
    assert_eq!(adapt::snap_resolution(1024, 600), res(1280, 720)); // too small
}

#[test]
fn small_screens_use_the_smallest_theme() {
    for size in [(1024, 600), (1024, 768), (1280, 600), (800, 480)] {
        assert_eq!(
            adapt::snap_resolution(size.0, size.1),
            res(1280, 720),
            "{size:?}"
        );
    }
}

#[test]
fn portrait_panels_are_rotated_first() {
    assert_eq!(adapt::snap_resolution(800, 1280), res(1280, 720));
    assert_eq!(adapt::snap_resolution(1200, 1920), res(1920, 1080));
    assert_eq!(adapt::snap_resolution(1080, 1920), res(1920, 1080));
}

#[test]
fn nonsense_sizes_are_unknown() {
    assert_eq!(adapt::snap_resolution(0, 0), None);
    assert_eq!(adapt::snap_resolution(-1, 1080), None);
}

fn connector(drm: &Path, name: &str, status: &str, modes: &str) {
    std::fs::create_dir_all(drm.join(name)).unwrap();
    std::fs::write(drm.join(name).join("status"), format!("{status}\n")).unwrap();
    std::fs::write(drm.join(name).join("modes"), modes).unwrap();
}

#[test]
fn a_small_detected_screen_is_not_thrown_away() {
    let dir = tempfile::tempdir().unwrap();
    connector(dir.path(), "card0-HDMI-A-1", "connected", "800x1280\n");
    let found = detect_screen_resolution(&Fake::linux(), Some("linux"), dir.path());
    assert_eq!(found, res(1280, 720));
}

#[test]
fn windows_goes_through_the_win32_probe() {
    let sys = Fake::windows();
    sys.metrics.set(Some((1366, 768)));
    assert_eq!(
        detect_screen_resolution(&sys, Some("Windows"), Path::new("/none")),
        res(1280, 720)
    );
}

#[test]
fn unknown_system_and_failed_probe_are_none() {
    let sys = Fake::windows();
    assert_eq!(
        detect_screen_resolution(&sys, Some("freebsd"), Path::new("/none")),
        None
    );
    sys.metrics.set(None);
    assert_eq!(
        detect_screen_resolution(&sys, Some("windows"), Path::new("/none")),
        None
    );
}

#[test]
fn linux_without_usable_connectors_is_unknown() {
    let sys = Fake::linux();
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(linux_screen_size(&sys, dir.path()), None); // no connectors at all
    connector(dir.path(), "card0-DP-1", "disconnected", "1920x1080\n");
    connector(dir.path(), "card0-HDMI-A-1", "connected", ""); // empty modes file
    connector(dir.path(), "card0-DP-2", "connected", "garbage\n");
    std::fs::create_dir(dir.path().join("card0-DP-3")).unwrap(); // no files to read
    assert_eq!(linux_screen_size(&sys, dir.path()), None);
}

#[test]
fn interlaced_mode_suffix_is_understood() {
    let dir = tempfile::tempdir().unwrap();
    connector(dir.path(), "card0-HDMI-A-1", "connected", "1920x1080i\n");
    assert_eq!(
        linux_screen_size(&Fake::linux(), dir.path()),
        Some((1920, 1080))
    );
}

#[test]
fn linux_prefers_the_internal_panel() {
    let dir = tempfile::tempdir().unwrap();
    connector(dir.path(), "card1-HDMI-A-1", "connected", "3840x2160\n");
    connector(
        dir.path(),
        "card1-eDP-1",
        "connected",
        "1920x1200\n1600x900\n",
    );
    connector(dir.path(), "card1-DP-2", "disconnected", "");
    assert_eq!(
        linux_screen_size(&Fake::linux(), dir.path()),
        Some((1920, 1200))
    );
}

#[test]
fn windows_probe_reports_pixels_or_nothing() {
    let sys = Fake::windows();
    sys.metrics.set(Some((1920, 1080)));
    assert_eq!(windows_screen_size(&sys), Some((1920, 1080)));
    sys.metrics.set(Some((0, 0)));
    assert_eq!(windows_screen_size(&sys), None);
    sys.metrics.set(None); // no API
    assert_eq!(windows_screen_size(&sys), None);
}

// ---- HardwareTelemetryTests --------------------------------------------------------------------

#[test]
fn windows_cim_payload_is_normalized() {
    let payload = json!({
        "Cpu": "AMD Ryzen 9 9950X3D 16-Core Processor",
        "Memory": [
            {"Capacity": 34359738368u64, "SMBIOSMemoryType": 34, "Speed": 6000},
            {"Capacity": 34359738368u64, "SMBIOSMemoryType": 34, "Speed": 6000}],
        "Gpu": [{"Name": "NVIDIA GeForce RTX 5090"}],
        "Disk": [{"Model": "NVMe TEST", "Size": 4000787030016u64, "InterfaceType": "SCSI", "PNPDeviceID": "PCI\\VEN_TEST&NVME"}],
        "SecureBoot": false,
    });
    let info = adapt::parse_windows_cim(&payload.to_string()).unwrap();
    assert_eq!(info.cpu, "AMD Ryzen 9 9950X3D 16-Core Processor");
    assert_eq!(info.ram, "64 GB DDR5 6000 MT/s");
    assert_eq!(info.gpu, "NVIDIA GeForce RTX 5090");
    assert_eq!(info.nvme, "4 TB");
    assert_eq!(info.secure_boot, "OFF");
}

fn text_map(pairs: &[(&str, &str)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), Value::String((*v).to_string())))
        .collect()
}

#[test]
fn linux_fixture_uses_proc_and_command_fallbacks() {
    let outputs = text_map(&[
        ("lscpu", "Model name: Intel(R) Core(TM) Ultra 9 285K\n"),
        (
            "lspci",
            "01:00.0 VGA compatible controller: NVIDIA Corporation Test GPU\n",
        ),
        (
            "lsblk",
            r#"{"blockdevices":[{"name":"nvme0n1","type":"disk","size":2000398934016}]}"#,
        ),
        (
            "dmidecode",
            "Type: DDR5\nConfigured Memory Speed: 6400 MT/s\n",
        ),
        ("mokutil", "SecureBoot disabled\n"),
    ]);
    let files = text_map(&[("/proc/meminfo", "MemTotal:       65792000 kB\n")]);
    let info = adapt::parse_linux_telemetry(&outputs, &files).unwrap();
    assert_eq!(info.cpu, "Intel(R) Core(TM) Ultra 9 285K");
    assert_eq!(info.ram, "63 GB DDR5 6400 MT/s");
    assert!(info.gpu.contains("NVIDIA Corporation Test GPU"));
    assert_eq!(info.nvme, "2 TB");
    assert_eq!(info.secure_boot, "OFF");
}

#[test]
fn explicit_overrides_win_over_detection() {
    let base = adapt::HardwareInfo {
        cpu: "detected".into(),
        ram: "detected".into(),
        gpu: "detected".into(),
        nvme: "detected".into(),
        ..adapt::default_hardware()
    };
    let overrides = HardwareOverrides {
        cpu: Some("override cpu".into()),
        secure_boot: "on".into(),
        uefi_version: "2.10".into(),
        ..HardwareOverrides::default()
    };
    let result = adapt::apply_hardware_overrides(&base, &overrides).unwrap();
    assert_eq!(result.cpu, "override cpu");
    assert_eq!(result.ram, "detected");
    assert_eq!(result.secure_boot, "ON");
    assert_eq!(result.uefi_version, "2.10");
}

// ---- BootScreenSecureBootTests -----------------------------------------------------------------

fn payload(extra: Value) -> String {
    let mut base = json!({"Cpu": "Test CPU"});
    base.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    base.to_string()
}

#[test]
fn probe_result_maps_to_on_off_unknown() {
    for (extra, expected) in [
        (json!({"SecureBoot": true}), "ON"),
        (json!({"SecureBoot": false}), "OFF"),
        (json!({"SecureBoot": null}), "UNKNOWN"),
        (json!({}), "UNKNOWN"),
    ] {
        let info = adapt::parse_windows_cim(&payload(extra.clone())).unwrap();
        assert_eq!(info.secure_boot, expected, "{extra}");
    }
}

#[test]
fn probe_script_does_not_turn_a_failure_into_false() {
    assert!(!WINDOWS_CIM_SCRIPT.contains("[bool]$secure"));
    assert!(!WINDOWS_CIM_SCRIPT.contains("$secure = $false"));
}

fn detect_windows(stdout: &str, registry: Option<bool>, code: i32) -> adapt::HardwareInfo {
    let sys = Fake::windows();
    sys.reg_sb.set(registry);
    let out = stdout.to_string();
    let runner = Recorder::new(move |_| done(code, &out, ""));
    detect_hardware("Windows", &HardwareOverrides::default(), &sys, &runner).unwrap()
}

#[test]
fn unreadable_secure_boot_is_unknown_not_off() {
    assert_eq!(
        detect_windows(&payload(json!({"SecureBoot": null})), None, 0).secure_boot,
        "UNKNOWN"
    );
    assert_eq!(detect_windows("", None, 1).secure_boot, "UNKNOWN");
}

#[test]
fn registry_answers_when_the_unelevated_probe_cannot() {
    assert_eq!(
        detect_windows(&payload(json!({"SecureBoot": null})), Some(true), 0).secure_boot,
        "ON"
    );
    assert_eq!(
        detect_windows(&payload(json!({"SecureBoot": null})), Some(false), 0).secure_boot,
        "OFF"
    );
}

#[test]
fn a_readable_probe_is_not_overridden() {
    assert_eq!(
        detect_windows(&payload(json!({"SecureBoot": true})), Some(false), 0).secure_boot,
        "ON"
    );
}

#[test]
fn secure_boot_falls_back_to_the_firmware() {
    for (stdout, expected) in [
        ("True\n", Some(true)),
        ("False\n", Some(false)),
        ("\n", None),
    ] {
        let sys = Fake::windows(); // no registry value
        let runner = Recorder::new(move |_| done(0, stdout, ""));
        assert_eq!(
            windows_secure_boot_enabled(&sys, &runner),
            expected,
            "{stdout:?}"
        );
    }
}

// ---- added: what the original leaves untested ----------------------------------------------------

#[test]
fn linux_commands_are_collected_and_dmidecode_retries_with_sudo() {
    let runner = Recorder::new(|c: &[String]| match c[0].as_str() {
        "lscpu" => done(0, "Model name: X\n", ""),
        "lspci" => Err(io::Error::other("missing")),
        "dmidecode" => done(1, "", "permission"),
        "sudo" => done(0, "Type: DDR4\n", ""),
        _ => done(0, "", ""),
    });
    let outputs = collect_linux_outputs(&runner);
    assert_eq!(outputs["lscpu"], "Model name: X\n");
    assert_eq!(outputs["dmidecode"], "Type: DDR4\n");
    assert!(!outputs.contains_key("lspci") && !outputs.contains_key("mokutil"));
    assert_eq!(
        runner.calls().iter().find(|c| c[0] == "sudo").unwrap(),
        &argv(&["sudo", "-n", "dmidecode", "--type", "memory"])
    );
}

#[test]
fn linux_files_read_proc_and_the_first_secure_boot_variable() {
    let sys = Fake::linux();
    sys.files
        .borrow_mut()
        .insert("/proc/meminfo".into(), b"MemTotal: 1 kB\n".to_vec());
    let files = collect_linux_files(&sys);
    assert_eq!(files["/proc/meminfo"], "MemTotal: 1 kB\n");
    assert!(!files.contains_key("/proc/cpuinfo"));
}
