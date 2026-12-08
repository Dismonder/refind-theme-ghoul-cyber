//! tests/test_install_robustness.py BluetoothTests (the parts that read the device listings).

use crate::adapt;

const LINUX_INPUT: &str = "\
I: Bus=0019 Vendor=0000 Product=0001 Version=0000
N: Name=\"Power Button\"
H: Handlers=kbd event0
B: EV=3

I: Bus=0005 Vendor=046d Product=b342 Version=0001
N: Name=\"Logitech K380\"
H: Handlers=sysrq kbd leds event7
B: EV=12001f
B: KEY=1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe

I: Bus=0005 Vendor=046d Product=b034 Version=0001
N: Name=\"MX Master 3\"
H: Handlers=mouse2 event8
B: EV=17
";

const LAPTOP_KEYBOARD: &str = "
I: Bus=0011 Vendor=0001 Product=0001 Version=ab83
N: Name=\"AT Translated Set 2 keyboard\"
H: Handlers=sysrq kbd leds event3
B: EV=120013
B: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe
";

#[test]
fn linux_bluetooth_only_desktop() {
    let devices = adapt::parse_linux_input_devices(LINUX_INPUT).unwrap();
    assert_eq!(devices.bluetooth, ["Logitech K380", "MX Master 3"]);
    assert!(!devices.wired_keyboard); // the power button is not a keyboard
}

#[test]
fn linux_laptop_keyboard_counts_as_wired() {
    let devices =
        adapt::parse_linux_input_devices(&format!("{LINUX_INPUT}{LAPTOP_KEYBOARD}")).unwrap();
    assert!(devices.wired_keyboard);
}

#[test]
fn windows_device_classes() {
    let listing = [
        r"Keyboard|HID\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002046D_PID&B342\9&1|HID Keyboard Device",
        r"Mouse|HID\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&02046D\8&2|HID-compliant mouse",
        r"Keyboard|ROOT\RDP_KBD\0000|Terminal Server Keyboard Driver",
    ]
    .join("\n");
    let devices = adapt::parse_windows_input_devices(&listing).unwrap();
    assert_eq!(devices.bluetooth, ["Bluetooth keyboard", "Bluetooth mouse"]);
    assert!(!devices.wired_keyboard);
    let wired = adapt::parse_windows_input_devices(&format!(
        "{listing}\nKeyboard|HID\\VID_046D&PID_C52B&MI_00\\7&1|HID Keyboard Device"
    ))
    .unwrap();
    assert!(wired.wired_keyboard);
}
