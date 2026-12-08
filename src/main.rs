#![forbid(unsafe_code)]
//! libinput — input device discovery and per-device option management.
//!
//! Commands:
//!   discover                 Scan /sys/class/input and list devices
//!   list                     List registered devices
//!   info <dev>               Show one device (eventN, name substring, or path)
//!   set <dev> <key> <value>  Set a device option (persisted to config file)
//!   unset <dev> <key>        Remove a device option override
//!   options                  List valid option keys
//!   config                   Print current overrides as INI
//!   overrides                List stored (device, key, value) triples
//!
//! Devices are discovered from sysfs on every invocation; option overrides
//! persist in $SIGMAOS_LIBINPUT_CONF or
//! $XDG_STATE_HOME/sigmaos/libinput.conf (default ~/.local/state/...).

use libinput::InputManager;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const OPTIONS: &[&str] = &[
    "left-handed",
    "natural-scrolling",
    "tap-to-click",
    "tap-and-drag",
    "dwt",
    "middle-button-emulation",
    "scroll-method",
    "accel-speed",
    "accel-profile",
    "enabled",
];

fn usage() -> ! {
    eprintln!("usage: libinput <discover|list|info|set|unset|options|config|overrides> [args]");
    std::process::exit(2);
}

fn config_path() -> PathBuf {
    std::env::var_os("SIGMAOS_LIBINPUT_CONF")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("XDG_STATE_HOME")
                .map(|h| PathBuf::from(h).join("sigmaos/libinput.conf"))
        })
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join(".local/state/sigmaos/libinput.conf"))
        })
        .unwrap_or_else(|| PathBuf::from("libinput.conf"))
}

/// Load persisted overrides first so they apply during device discovery.
fn manager() -> InputManager {
    let mgr = InputManager::new();
    let path = config_path();
    if let Err(e) = mgr.load_config_file(&path) {
        eprintln!("warning: cannot load {}: {e}", path.display());
    }
    let _ = mgr.discover();
    mgr
}

fn save_config(mgr: &InputManager) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match mgr.save_config(&path) {
        Ok(()) => println!("saved {}", path.display()),
        Err(e) => eprintln!("warning: save failed: {e}"),
    }
}

/// Find a device by event node ("event3", "/dev/input/event3"), exact name,
/// or unique name substring.
fn find_device(mgr: &InputManager, query: &str) -> Option<libinput::InputDevice> {
    let devices = mgr.list_devices();
    let q = query.trim_start_matches("/dev/input/");
    devices
        .iter()
        .find(|d| d.dev_node == Path::new(query) || d.dev_node.ends_with(q) || d.name == query)
        .or_else(|| {
            let lq = query.to_lowercase();
            devices.iter().find(|d| d.name.to_lowercase().contains(&lq))
        })
        .cloned()
}

fn print_device(d: &libinput::InputDevice) {
    println!("{}  {}", d.dev_node.display(), d.name);
    println!(
        "  type={} vendor={:#06x} product={:#06x} enabled={}",
        d.device_type.as_str(),
        d.vendor_id,
        d.product_id,
        d.enabled
    );
    let c = &d.capabilities;
    println!(
        "  caps: pointer={} abs={} touch={} touchpad={} kbd={} scroll={} pressure={}",
        c.has_pointer,
        c.has_pointer_absolute,
        c.has_touch,
        c.has_touchpad,
        c.has_keyboard,
        c.has_scroll,
        c.has_pressure
    );
    println!(
        "  opts: left-handed={} natural-scroll={} tap-to-click={} tap-and-drag={} dwt={} accel={:?}@{:.2}",
        d.left_handed,
        d.natural_scrolling,
        d.tap_to_click,
        d.tap_and_drag,
        d.dwt,
        d.accel_profile,
        d.accel_speed
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { usage() };
    let mgr = manager();

    match cmd.as_str() {
        "discover" => {
            let n = mgr.discover();
            println!("{n} new devices");
            for d in mgr.list_devices() {
                println!("{}\t{}", d.dev_node.display(), d.device_type.as_str());
            }
            ExitCode::SUCCESS
        }
        "list" => {
            for d in mgr.list_devices() {
                println!(
                    "{}\t{}\t{}",
                    d.dev_node.display(),
                    d.device_type.as_str(),
                    d.name
                );
            }
            ExitCode::SUCCESS
        }
        "info" => {
            let Some(q) = args.get(1) else { usage() };
            match find_device(&mgr, q) {
                Some(d) => {
                    print_device(&d);
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("no such device: {q}");
                    ExitCode::FAILURE
                }
            }
        }
        "set" => {
            let (Some(q), Some(key), Some(value)) = (args.get(1), args.get(2), args.get(3)) else {
                usage();
            };
            if !OPTIONS.contains(&key.as_str()) {
                eprintln!("unknown option: {key} (see `options`)");
                return ExitCode::FAILURE;
            }
            let Some(d) = find_device(&mgr, q) else {
                eprintln!("no such device: {q}");
                return ExitCode::FAILURE;
            };
            match mgr.set_option(&d.dev_node, key, value) {
                Ok(()) => {
                    save_config(&mgr);
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("set failed: {e:?}");
                    ExitCode::FAILURE
                }
            }
        }
        "unset" => {
            let (Some(q), Some(key)) = (args.get(1), args.get(2)) else {
                usage();
            };
            let Some(d) = find_device(&mgr, q) else {
                eprintln!("no such device: {q}");
                return ExitCode::FAILURE;
            };
            if mgr.remove_option(&d.dev_node, key) {
                println!("removed {key} override for {}", d.dev_node.display());
                save_config(&mgr);
                ExitCode::SUCCESS
            } else {
                println!("no override for {key} on {}", d.dev_node.display());
                ExitCode::SUCCESS
            }
        }
        "options" => {
            for k in OPTIONS {
                println!("{k}");
            }
            ExitCode::SUCCESS
        }
        "config" => {
            print!("{}", mgr.export_config());
            ExitCode::SUCCESS
        }
        "overrides" => {
            for (dev, k, v) in mgr.overrides() {
                println!("{dev}\t{k}={v}");
            }
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}
