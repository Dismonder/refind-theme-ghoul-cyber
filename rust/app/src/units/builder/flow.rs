//! `main` of the original (`build_and_deploy_theme.py:7242`) after argument parsing: every mode, the
//! messages (stdout or stderr) and the exit codes. All output goes through `System::out` and
//! `System::err`, so the elevated children can log to a file and tests can capture everything.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use deploy::adapt::{HardwareInfo as DetectedHardware, HardwareOverrides};
use deploy::detect::{detect_hardware, detect_input_devices, detect_screen_resolution};
use deploy::linux::{
    LinuxDeployArgs, apply_deployment, bootstrap_linux_dependencies, linux_package_manager,
    package_manager, run_linux_deploy,
};
use deploy::native::{self, BootChoice, BootManager};
use deploy::plan::deployment_plan_from_json;
use deploy::sys::{Ctx, System, SystemExt};
use deploy::windows::{
    WindowsArgs, WindowsInstallOptions, install_native_windows, install_theme_windows,
    open_child_log, remove_native_windows, remove_refind_windows, run_windows_install_for,
    run_windows_remove, run_windows_remove_native,
};
use render::types::{HardwareInfo, Resolution, Skin};
use serde_json::{Value, json};

use super::argparse::Parsed;
use super::font_text;
use super::machine::{Machine, Redirect};
use super::paths::{PyPath, expand_and_resolve, is_file, os_text, read_json_file};
use super::pyrepr;
use super::verify::PilkitVerifier;

pub const THEME_NAME: &str = "ghoul-cyber";
const DEFAULT_CONFIG_NAME: &str = "boot-config.json";

/// The message of a `ThemeError`, `ValueError` or `OSError`: `main` prints it as `ghoul-cyber: <msg>`.
type R<T> = Result<T, String>;

/// What `build_theme` is asked for.
pub struct BuildRequest {
    pub source_dir: PathBuf,
    pub output_dir: PathBuf,
    pub resolution: Resolution,
    pub hardware: HardwareInfo,
    pub font: Option<PathBuf>,
    pub skin: Option<Skin>,
    pub options: Value,
}

/// `build_theme`: prints `[n/5] ...` through the callback and returns the folder it published.
pub type BuildFn<'a> = dyn Fn(&BuildRequest, &mut dyn FnMut(u32, &str)) -> R<PathBuf> + 'a;

/// The build of this program: `render::build_theme_with_progress`.
pub fn render_build(request: &BuildRequest, progress: &mut dyn FnMut(u32, &str)) -> R<PathBuf> {
    render::build_theme_with_progress(
        &request.source_dir,
        &request.output_dir,
        request.resolution,
        &request.hardware,
        request.font.as_deref(),
        request.skin.as_ref(),
        Some(&request.options),
        progress,
    )
    .map(|build| build.output_dir)
    .map_err(|error| error.to_string())
}

/// The exit code of the run; everything it prints went through the machine's `System`.
pub fn run(m: &Machine, p: &Parsed, given: &[String]) -> i32 {
    if p.windows_install.is_some() || p.windows_remove {
        return child(m, p);
    }
    if let Some(png) = &p.preview
        && !(p.remove_native || p.remove_refind || p.list_themes)
    {
        return match preview(m, p, given, png) {
            Ok(()) => 0,
            Err(message) => {
                m.ctx.sys.eprintln(&format!("ghoul-cyber: {message}"));
                1
            }
        };
    }
    match body(m, p, given) {
        Ok(()) => 0,
        Err(message) => {
            m.ctx.sys.eprintln(&format!("ghoul-cyber: {message}"));
            2
        }
    }
}

fn theme_message<E: std::fmt::Display>(error: E) -> String {
    error.to_string()
}

fn port_message(text: String) -> String {
    deploy::sys::from_port(text).message
}

// ---------------------------------------------------------------------------------------------
// The elevated children (`--_windows-install`, `--_windows-remove`)
// ---------------------------------------------------------------------------------------------

/// Started by `run_elevated`: logs to the file the unprivileged parent reads back. Exit codes as the
/// original: 0 done, 2 `OSError`/`ThemeError`/`ValueError` (or an unusable log), 1 anything else.
fn child(m: &Machine, p: &Parsed) -> i32 {
    let outer = m.ctx.sys;
    let log: Option<Rc<RefCell<std::fs::File>>> = match &p.log {
        Some(path) => match open_child_log(&PyPath::new(path).fs) {
            Ok(file) => Some(Rc::new(RefCell::new(file))),
            Err(_) => return 2,
        },
        None => None,
    };
    let sink = |log: Rc<RefCell<std::fs::File>>| -> Box<dyn Fn(&str)> {
        use std::io::Write;
        Box::new(move |text: &str| {
            let mut file = log.borrow_mut();
            let _ = file.write_all(text.as_bytes());
            let _ = file.flush();
        })
    };
    let redirected = log
        .as_ref()
        .map(|log| Redirect::new(outer, sink(Rc::clone(log)), sink(Rc::clone(log))));
    let sys: &dyn System = match &redirected {
        Some(redirect) => redirect,
        None => outer,
    };
    let ctx = Ctx {
        sys,
        runner: m.ctx.runner,
        http: m.ctx.http,
    };
    let work = || -> deploy::sys::Result<()> {
        if p.windows_remove {
            // `--remove-native` and `--remove-refind` may come together; neither alone means rEFInd
            if p.remove_native {
                remove_native_windows(&ctx, p.dry_run)?;
            }
            if p.remove_refind || !p.remove_native {
                remove_refind_windows(&ctx, p.dry_run)?;
            }
            Ok(())
        } else if p.boot_manager == Some(BootManager::Native) {
            let theme = p.windows_install.as_deref().unwrap_or_default();
            install_native_windows(&ctx, &PyPath::new(theme).fs, m.efi, p.dry_run, None).map(|_| ())
        } else {
            let theme = p.windows_install.as_deref().unwrap_or_default();
            let refind_dir = p.refind_dir.as_deref().map(|d| PyPath::new(d).fs);
            let refind_zip = p.refind_zip.as_deref().map(|z| PyPath::new(z).fs);
            let options = WindowsInstallOptions {
                refind_zip: refind_zip.as_deref(),
                extra_bytes: 0,
                dry_run: p.dry_run,
                fetch: None,
            };
            // the invoking user already validated the build; the child may run as another account
            install_theme_windows(
                &ctx,
                &PyPath::new(theme).fs,
                refind_dir.as_deref(),
                &options,
                None,
            )
            .map(|_| ())
        }
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            sys.println(&format!("ghoul-cyber: {error}"));
            2
        }
        Err(payload) => {
            let text = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_else(|| "panic".to_string());
            sys.println(&format!("ghoul-cyber: unexpected error: {text}"));
            1
        }
    }
}

// ---------------------------------------------------------------------------------------------
// main
// ---------------------------------------------------------------------------------------------

fn body(m: &Machine, p: &Parsed, given: &[String]) -> R<()> {
    let ctx = &m.ctx;
    let sys = ctx.sys;
    if p.remove_native {
        return run_windows_remove_native(ctx, p.dry_run, &m.self_exe, p.remove_refind)
            .map_err(theme_message);
    }
    if p.remove_refind {
        return run_windows_remove(ctx, p.dry_run, &m.self_exe).map_err(theme_message);
    }
    if p.list_themes {
        sys.println(THEME_NAME);
        for name in render::list_skins(&m.script_dir.join("themes")) {
            sys.println(&name);
        }
        return Ok(());
    }
    let font = p.font.as_deref().map(PyPath::new);
    if !p.check_config && p.apply_plan.is_none() {
        // before anything is printed
        ensure_graphics(m, font.as_ref(), p.dry_run)?;
    }
    let config = config_path(m, p);
    let defaults = port(builder_core::port::default_options())?;
    let mut options = defaults.clone();
    let mut raw = Value::Object(serde_json::Map::new());
    let mut theme = p.theme.clone();
    let mut configured_manager = None;
    if let Some(path) = &config {
        let loaded = load_options(sys, path)?;
        options = loaded;
        sys.println(&format!("using customisation: {}", path.shown));
        raw = read_json_file(path)?;
        // validated by `load_options`; the command line wins, as for `--theme`
        configured_manager = config_boot_manager(&raw).ok().flatten();
        if let Some(value) = raw.get("theme")
            && truthy(value)
            && !given.iter().any(|word| word.starts_with("--theme"))
        {
            theme = py_str(value);
        }
    }
    let boot_manager = p.boot_manager.or(configured_manager).unwrap_or_default();
    if let Some(plan_file) = &p.apply_plan {
        return apply_plan(m, plan_file);
    }
    let (options, resolution) = resolve_build_settings(m, p, options, &raw, &defaults)?;
    let (big, small) = icon_geometry(&options, resolution)?;
    if p.check_config {
        sys.println(&format!(
            "theme: {theme}   resolution: {resolution}   icons: {big}/{small} px"
        ));
        let conf = render::options::render_theme_conf(&options, resolution, big, small)
            .map_err(theme_message)?;
        sys.out(&conf);
        sys.println("configuration OK");
        return Ok(());
    }
    let efi = match boot_manager {
        BootManager::Native => Some(m.efi.ok_or_else(|| native::NO_IMAGE.to_string())?),
        BootManager::Refind => None,
    };
    let skin = if theme == THEME_NAME {
        None
    } else {
        Some(render::load_skin(&theme, &m.script_dir.join("themes")).map_err(theme_message)?)
    };
    let overrides = HardwareOverrides {
        cpu: p.cpu.clone(),
        ram: p.ram.clone(),
        gpu: p.gpu.clone(),
        nvme: p.nvme.clone(),
        uefi_version: p.uefi_version.clone(),
        secure_boot: p.secure_boot.clone(),
    };
    let detected =
        detect_hardware(&sys.platform(), &overrides, sys, ctx.runner).map_err(theme_message)?;
    let request = BuildRequest {
        source_dir: p.source_dir.as_deref().map_or_else(
            || m.script_dir.clone(),
            |d| expand_and_resolve(&PyPath::new(d).fs),
        ),
        output_dir: p.output_dir.as_deref().map_or_else(
            || m.script_dir.join("dist").join(THEME_NAME),
            |d| expand_and_resolve(&PyPath::new(d).fs),
        ),
        resolution,
        hardware: hardware_of(&detected),
        font: font.as_ref().map(|f| f.fs.clone()),
        skin,
        options: options.clone(),
    };
    if same_folder(&request.source_dir, &request.output_dir) {
        return Err(
            "--output-dir is the source folder; choose another folder so the source images are not overwritten"
                .to_string(),
        );
    }
    let output_dir = (m.build)(&request, &mut |step, message| {
        sys.println(&deploy::files::progress(step, message));
    })?;
    if let (Some(efi), true) = (efi, p.build_only) {
        // everything the ESP folder needs but the firmware entry, to inspect or boot in a VM
        let files = native::native_files(&output_dir, efi, &[]).map_err(theme_message)?;
        native::write_tree(&output_dir.join(native::BUILD_ONLY_DIR), &files)
            .map_err(theme_message)?;
    }
    let platform = sys.platform();
    if platform.to_lowercase() == "linux" && !p.build_only {
        let args = LinuxDeployArgs {
            dry_run: p.dry_run,
            refind_dir: p.refind_dir.as_deref().map(|d| PyPath::new(d).fs),
            non_interactive: p.non_interactive,
            install_refind: p.install_refind,
            extra_tools: tuple_strings(options.get("refind.extra_tools")),
            boot: BootChoice {
                manager: boot_manager,
                efi,
            },
        };
        run_linux_deploy(
            ctx,
            &output_dir,
            &args,
            &m.paths,
            &m.self_exe,
            Some(&PilkitVerifier),
        )
        .map_err(theme_message)?;
    } else if platform == "Windows" && p.install && !p.build_only {
        let args = WindowsArgs {
            refind_dir: p.refind_dir.as_deref().map(|d| PyPath::new(d).fs),
            refind_zip: p.refind_zip.as_deref().map(|z| PyPath::new(z).fs),
            dry_run: p.dry_run,
        };
        run_windows_install_for(
            ctx,
            &output_dir,
            &args,
            &m.self_exe,
            Some(&PilkitVerifier),
            None,
            BootChoice {
                manager: boot_manager,
                efi,
            },
        )
        .map_err(theme_message)?;
    }
    sys.println(&format!("ghoul-cyber ready: {}", output_dir.display()));
    Ok(())
}

/// `--_preview PNG` (hidden, for Theme Studio): the preview of the theme with the settings of the
/// configuration, written to `png`. Placeholder hardware, no screen or machine probing, no output.
/// ADR-037.
fn preview(m: &Machine, p: &Parsed, given: &[String], png: &str) -> R<()> {
    let width = match &p.preview_width {
        None => 1280,
        Some(text) => text
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|w| (160..=7680).contains(w))
            .ok_or_else(|| {
                format!(
                    "--_preview-width: expected a whole number from 160 to 7680, got {}",
                    pyrepr::repr(text)
                )
            })?,
    };
    let mut options = port(builder_core::port::default_options())?;
    let mut theme = p.theme.clone();
    if let Some(path) = config_path(m, p) {
        options = load_options(m.ctx.sys, &path)?;
        // validated by `load_options`; the command line wins, as for the builds
        if let Some(value) = read_json_file(&path)?.get("theme")
            && truthy(value)
            && !given.iter().any(|word| word.starts_with("--theme"))
        {
            theme = py_str(value);
        }
    }
    let source_dir = p.source_dir.as_deref().map_or_else(
        || m.script_dir.clone(),
        |d| expand_and_resolve(&PyPath::new(d).fs),
    );
    let image = render::render_preview(&theme, &options, None, width, &source_dir, None)
        .map_err(theme_message)?;
    render::build::save_png(&image, &PyPath::new(png).fs).map_err(theme_message)
}

/// Both names lead to one folder: the same real folder when they exist, else the same resolved name
/// (on Windows without regard to letter case). Not in the original, which overwrites the source art.
fn same_folder(a: &Path, b: &Path) -> bool {
    if let (Ok(a), Ok(b)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return a == b;
    }
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

/// `--_apply-plan`: the elevated Linux child only copies files the parent built. The plan says which
/// boot manager it is for; neither `--boot-manager` nor the configuration the child happens to find
/// (it may differ from the parent's view) decides that.
fn apply_plan(m: &Machine, plan_file: &str) -> R<()> {
    let sys = m.ctx.sys;
    let path = PyPath::new(plan_file);
    let bytes = std::fs::read(&path.fs).map_err(|e| os_text(&e, &path.shown))?;
    let payload = String::from_utf8(bytes).map_err(|e| utf8_message(&e))?;
    if native::plan_kind(&payload).map_err(theme_message)? == BootManager::Native {
        let plan = native::plan_from_json(&payload).map_err(theme_message)?;
        let efi = m.efi.ok_or_else(|| native::NO_IMAGE.to_string())?;
        native::apply_linux(&m.ctx, &plan, efi, Some(&PilkitVerifier)).map_err(theme_message)?;
        sys.println("ghoul-cyber deployment completed");
        return Ok(());
    }
    let plan = deployment_plan_from_json(sys, &payload, true, Some(&PilkitVerifier))
        .map_err(theme_message)?;
    apply_deployment(&m.ctx, &plan, Some(&PilkitVerifier), &m.paths.mount_base)
        .map_err(theme_message)?;
    sys.println("ghoul-cyber deployment completed");
    Ok(())
}

/// `str(UnicodeDecodeError)` of `read_text(encoding="utf-8")`.
fn utf8_message(error: &std::string::FromUtf8Error) -> String {
    let at = error.utf8_error().valid_up_to();
    let byte = error.as_bytes()[at];
    let reason = match error.utf8_error().error_len() {
        None => "unexpected end of data",
        Some(_) if (0x80..0xC2).contains(&byte) || byte >= 0xF5 => "invalid start byte",
        Some(_) => "invalid continuation byte",
    };
    format!("'utf-8' codec can't decode byte 0x{byte:02x} in position {at}: {reason}")
}

// ---------------------------------------------------------------------------------------------
// Fonts (`_ensure_graphics_dependencies`, without the Pillow bootstrap)
// ---------------------------------------------------------------------------------------------

/// `--font` must name a font that loads; a typo must not fall back silently.
fn validate_explicit_font(font: &PyPath) -> R<()> {
    if !render::types::expanduser(&font.fs).is_file() {
        return Err(format!("--font {}: no such file", font.shown));
    }
    render::fonts::find_font(Some(&font.fs), 12)
        .map(|_| ())
        // the FreeType of the rasteriser names a file that is not a font by other words than the
        // one in Pillow's wheel
        .map_err(|error| {
            let bytes = std::fs::read(render::types::expanduser(&font.fs)).unwrap_or_default();
            font_text::pillow_wording(&theme_message(error), &bytes)
        })
}

/// `_planned_package`: the package a real run would install, for messages.
fn planned_package(sys: &dyn System, item: &str) -> String {
    let manager = linux_package_manager(&|name| sys.which(name));
    match manager
        .and_then(package_manager)
        .and_then(|spec| spec.package(item))
    {
        Some(package) => format!("{package} ({})", manager.unwrap_or_default()),
        None => format!("the {item} package of your distribution"),
    }
}

fn ensure_graphics(m: &Machine, font: Option<&PyPath>, dry_run: bool) -> R<()> {
    let sys = m.ctx.sys;
    if let Some(font) = font {
        validate_explicit_font(font)?;
    }
    let explicit = font.map(|f| f.fs.as_path());
    if render::fonts::is_monospace_font_available(explicit) {
        return Ok(());
    }
    if sys.platform().to_lowercase() != "linux" {
        return Err(
            "no monospace font found (Cascadia Mono, Consolas or DejaVu Sans Mono); \
                    pass one with --font C:/path/to/font.ttf"
                .to_string(),
        );
    }
    if dry_run {
        sys.println(&format!(
            "dry run: no monospace font found; a real run would install {} first (nothing was changed)",
            planned_package(sys, "font")
        ));
        return Ok(());
    }
    bootstrap_linux_dependencies(&m.ctx, &["font"], None).map_err(theme_message)?;
    if !render::fonts::is_monospace_font_available(explicit) {
        return Err(
            "ttf-dejavu was installed but no usable monospace font is available; pass --font"
                .to_string(),
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Options and settings
// ---------------------------------------------------------------------------------------------

fn port<T>(result: Result<T, String>) -> R<T> {
    result.map_err(port_message)
}

/// The customisation file of the run: `--config`, else `boot-config.json` next to the program.
fn config_path(m: &Machine, p: &Parsed) -> Option<PyPath> {
    if p.no_config {
        return None;
    }
    if let Some(text) = &p.config {
        return Some(PyPath::new(text));
    }
    let default = m.script_dir.join(DEFAULT_CONFIG_NAME);
    is_file(&default).then(|| PyPath {
        shown: default.to_string_lossy().into_owned(),
        fs: default,
    })
}

fn tuple_items(value: &Value) -> R<&Vec<Value>> {
    value
        .get("$tuple")
        .and_then(Value::as_array)
        .ok_or_else(|| "internal error: a tuple was expected".to_string())
}

fn tuple_strings(value: Option<&Value>) -> Vec<String> {
    let items = value
        .and_then(|v| v.get("$tuple").or(Some(v)))
        .and_then(Value::as_array);
    items
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn strings(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// The configuration key that picks the boot manager. It is not in the ported option table (that
/// would change `default_options` and `validate_options`, which the recorded cases verify): it is
/// taken out before `validate_options` and checked here (ADR-033).
const BOOT_MANAGER_KEY: &str = "boot_manager";

fn config_boot_manager(raw: &Value) -> R<Option<BootManager>> {
    match raw.get(BOOT_MANAGER_KEY) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .and_then(BootManager::parse)
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "{BOOT_MANAGER_KEY}: must be one of {}",
                    BootManager::CHOICES.join(", ")
                )
            }),
    }
}

/// `load_options(path)` for a given file: the warnings on stderr, any error aborts the run.
fn load_options(sys: &dyn System, path: &PyPath) -> R<Value> {
    let raw = read_json_file(path)?;
    let mut known = raw.clone();
    if let Some(map) = known.as_object_mut() {
        map.remove(BOOT_MANAGER_KEY);
    }
    let checked = port(builder_core::port::validate_options(Some(known)))?;
    let [options, errors, warnings] = tuple_items(&checked)?.as_slice() else {
        return Err("internal error: validate_options".to_string());
    };
    for warning in strings(warnings) {
        sys.eprintln(&format!("warning: {}: {warning}", path.name()));
    }
    let mut errors: Vec<String> = strings(errors).into_iter().map(str::to_string).collect();
    errors.extend(config_boot_manager(&raw).err());
    if !errors.is_empty() {
        return Err(format!(
            "invalid configuration {}:\n  - {}",
            path.shown,
            errors.join("\n  - ")
        ));
    }
    Ok(options.clone())
}

/// `_flatten(raw)` (`build_and_deploy_theme.py:927`): the dotted keys, nested mappings opened
/// unless the dotted name is itself an option.
fn flat_keys(
    raw: &serde_json::Map<String, Value>,
    prefix: &str,
    known: &HashSet<&str>,
) -> Vec<String> {
    let mut keys = Vec::new();
    for (key, value) in raw {
        let full = format!("{prefix}{key}");
        match value.as_object() {
            Some(inner) if !known.contains(full.as_str()) => {
                keys.extend(flat_keys(inner, &format!("{full}."), known));
            }
            _ => keys.push(full),
        }
    }
    keys
}

/// Python truthiness of a JSON value.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
    }
}

/// `str(value)` of a JSON value read by Python's `json`.
fn py_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => py_repr(other),
    }
}

fn py_repr(value: &Value) -> String {
    match value {
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Number(n) if n.is_f64() => {
            let f = n.as_f64().unwrap_or(0.0);
            if f.fract() == 0.0 && f.abs() < 1e16 {
                format!("{f:.1}")
            } else {
                format!("{f}")
            }
        }
        Value::Number(n) => n.to_string(),
        Value::String(text) => pyrepr::repr(text),
        Value::Array(list) => {
            let items: Vec<String> = list.iter().map(py_repr).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(map) => {
            let items: Vec<String> = map
                .iter()
                .map(|(k, v)| format!("{}: {}", pyrepr::repr(k), py_repr(v)))
                .collect();
            format!("{{{}}}", items.join(", "))
        }
    }
}

fn resolution_of(value: &Value) -> R<Resolution> {
    let attrs = value.get("attrs");
    let number = |name: &str| attrs.and_then(|a| a.get(name)).and_then(Value::as_i64);
    match (number("width"), number("height")) {
        (Some(width), Some(height)) => Ok(Resolution { width, height }),
        _ => Err("resolution must use WIDTHxHEIGHT".to_string()),
    }
}

fn icon_geometry(options: &Value, resolution: Resolution) -> R<(i64, i64)> {
    render::options::icon_geometry(options, resolution).map_err(theme_message)
}

/// `resolve_build_settings` (`build_and_deploy_theme.py:7212`): the resolution (explicit, else the
/// configuration, else the detected screen, else the option default) and the options with the
/// Bluetooth policy applied.
fn resolve_build_settings(
    m: &Machine,
    p: &Parsed,
    options: Value,
    raw: &Value,
    defaults: &Value,
) -> R<(Value, Resolution)> {
    let sys = m.ctx.sys;
    let resolution = match &p.resolution {
        Some(value) => resolution_of(value)?,
        None => {
            let known: HashSet<&str> = defaults
                .as_object()
                .map(|map| map.keys().map(String::as_str).collect())
                .unwrap_or_default();
            let configured = raw.as_object().is_some_and(|map| {
                flat_keys(map, "", &known)
                    .iter()
                    .any(|k| k == "layout.resolution")
            });
            let detected = if configured {
                None
            } else {
                detect_screen_resolution(sys, None, &m.paths.drm)
            };
            let chosen = match detected {
                Some(found) => Resolution {
                    width: found.width,
                    height: found.height,
                },
                None => {
                    let text = options
                        .get("layout.resolution")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let parsed = deploy::adapt::parse_resolution(text).map_err(theme_message)?;
                    Resolution {
                        width: parsed.width,
                        height: parsed.height,
                    }
                }
            };
            if detected.is_some() {
                sys.println(&format!(
                    "screen: {chosen} (detected; use --resolution to change it)"
                ));
            } else if !configured {
                sys.println(&format!(
                    "screen: could not detect the screen, using {chosen} (choose another with \
                     --resolution or layout.resolution in the configuration)"
                ));
            }
            chosen
        }
    };
    let mode = match &p.bluetooth {
        Some(mode) => mode.clone(),
        None => options
            .get("input.bluetooth")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    };
    let devices = if mode == "auto" {
        detect_input_devices(sys, None, m.ctx.runner).map(|found| {
            json!({"$object": "InputDevices", "attrs": {
                "bluetooth": {"$tuple": found.bluetooth},
                "wired_keyboard": found.wired_keyboard,
            }})
        })
    } else {
        None
    };
    let policy = port(builder_core::port::apply_bluetooth_policy(
        options, mode, devices,
    ))?;
    let [adjusted, notes] = tuple_items(&policy)?.as_slice() else {
        return Err("internal error: apply_bluetooth_policy".to_string());
    };
    for note in strings(notes) {
        sys.println(&format!("bluetooth: {note}"));
    }
    Ok((adjusted.clone(), resolution))
}

fn hardware_of(found: &DetectedHardware) -> HardwareInfo {
    HardwareInfo {
        cpu: found.cpu.clone(),
        ram: found.ram.clone(),
        gpu: found.gpu.clone(),
        nvme: found.nvme.clone(),
        uefi_version: found.uefi_version.clone(),
        secure_boot: found.secure_boot.clone(),
    }
}
