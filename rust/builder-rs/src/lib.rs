//! Python bindings for `build_and_deploy_theme.py`: generated from the signatures in `port.rs` by rust-anything.
//! Regenerate with `rust-anything refresh` after changing them.

#![allow(clippy::too_many_arguments)]
// Without the module (a front door links the crate as a plain library) nothing calls these.
#![cfg_attr(not(feature = "python-module"), allow(dead_code, unused_imports))]

use pyo3::prelude::*;

pub mod js;
pub mod port;
pub mod pyconv;
pub mod pynum;

#[allow(unused_imports)]
use pynum::Num;

fn error(message: String) -> PyErr {
    use pyo3::exceptions as e;
    const ORIGINAL_PACKAGES: &[&str] = &["build_and_deploy_theme"];
    /// The subclass that prints the message, made once per original class and kept, so every raise
    /// of the class gives the same type. It pickles through `_unpickled_error`, since pickle looks the
    /// name up and finds the original.
    fn printing<'py>(
        py: Python<'py>,
        class: &Bound<'py, pyo3::types::PyType>,
        base_str: &Bound<'py, PyAny>,
    ) -> Option<Bound<'py, pyo3::types::PyType>> {
        static MADE: pyo3::sync::PyOnceLock<Py<pyo3::types::PyDict>> =
            pyo3::sync::PyOnceLock::new();
        let made = MADE
            .get_or_init(py, || pyo3::types::PyDict::new(py).unbind())
            .bind(py);
        if let Ok(Some(found)) = made.get_item(class) {
            return found.cast_into().ok();
        }
        let attrs = pyo3::types::PyDict::new(py);
        attrs.set_item("__str__", base_str).ok()?;
        for key in ["__module__", "__qualname__", "__doc__"] {
            attrs.set_item(key, class.getattr(key).ok()?).ok()?;
        }
        static REDUCE: pyo3::sync::PyOnceLock<Option<Py<PyAny>>> = pyo3::sync::PyOnceLock::new();
        let reduce = REDUCE.get_or_init(py, || {
            let rebuild = NATIVE.get(py)?.bind(py).getattr("_unpickled_error").ok()?;
            let globals = pyo3::types::PyDict::new(py);
            py.run(
                cr"
def make(rebuild):
    def __reduce__(self):
        kind = f'{type(self).__module__}.{type(self).__name__}'
        state = getattr(self, '__dict__', None)
        return (rebuild, (kind, str(self)), state) if state else (rebuild, (kind, str(self)))
    return __reduce__
",
                Some(&globals),
                None,
            )
            .ok()?;
            Some(
                globals
                    .get_item("make")
                    .ok()??
                    .call1((rebuild,))
                    .ok()?
                    .unbind(),
            )
        });
        if let Some(reduce) = reduce {
            attrs.set_item("__reduce__", reduce.bind(py)).ok()?;
        }
        let built = py
            .import("builtins")
            .ok()?
            .getattr("type")
            .ok()?
            .call1((class.name().ok()?, (class,), attrs))
            .ok()?;
        let kept = made
            .call_method1("setdefault", (class, &built))
            .unwrap_or(built);
        kept.cast_into().ok()
    }
    /// The class made without running its `__init__`, for a constructor that takes other arguments
    /// than the message (or none): `__new__` keeps the message as the exception's `args`. A class
    /// whose own `__str__` reads what its `__init__` would have set is raised through a subclass of
    /// the same name and module that prints the message, so `except` on the class still catches it.
    fn without_init<'py>(
        py: Python<'py>,
        class: &Bound<'py, pyo3::types::PyType>,
        text: &str,
    ) -> Option<Bound<'py, PyAny>> {
        let builtins = py.import("builtins").ok()?;
        let base_str = builtins
            .getattr("BaseException")
            .ok()?
            .getattr("__str__")
            .ok()?;
        let target = if class.getattr("__str__").ok()?.is(&base_str) {
            class.clone()
        } else {
            printing(py, class, &base_str)?
        };
        let value = target.call_method1("__new__", (&target, text)).ok()?;
        // A `__new__` of the class's own may hand back another object: leave that one alone.
        if !value.is_instance(class).ok()? {
            return None;
        }
        // It may also drop its arguments: the message goes in `args` either way, through
        // `BaseException.args` itself, since the class may override `__setattr__`.
        builtins
            .getattr("BaseException")
            .ok()?
            .getattr("args")
            .ok()?
            .call_method1("__set__", (&value, (text,)))
            .ok()?;
        Some(value)
    }
    /// `Err("Kind: text")` for a `Kind` the match below does not know: a built-in exception's name or
    /// `package.module.Class`, called with the text, or made without its `__init__` when that takes
    /// other arguments. None when it names no `Exception` subclass or no instance can be made.
    fn named_error(kind: &str, text: &str) -> Option<PyErr> {
        Python::attach(|py| {
            // Each dotted part must be a Python identifier, by Python's own rules (`str.isidentifier`).
            let identifier = |part: &str| {
                pyo3::types::PyString::new(py, part)
                    .call_method0("isidentifier")
                    .and_then(|ok| ok.extract::<bool>())
                    .unwrap_or(false)
            };
            if !kind.split('.').all(identifier) {
                return None;
            }
            let (module, name) = kind.rsplit_once('.').unwrap_or(("builtins", kind));
            let target_mod = if module == "builtins" {
                py.import("builtins").ok()?.into_any()
            } else {
                let sys_modules = py.import("sys").ok()?.getattr("modules").ok()?;
                let top = module.split('.').next().unwrap_or(module);
                match sys_modules.get_item(module) {
                    Ok(loaded) => loaded,
                    Err(_) if ORIGINAL_PACKAGES.contains(&top) => {
                        py.import(module).ok()?.into_any()
                    }
                    Err(_) => return None,
                }
            };
            let class = target_mod.getattr(name).ok()?;
            let class = class.cast_into::<pyo3::types::PyType>().ok()?;
            if !class
                .is_subclass_of::<pyo3::exceptions::PyException>()
                .ok()?
            {
                return None;
            }
            let value = match class.call1((text,)) {
                Ok(value) if value.is_instance(&class).ok()? => value,
                _ => without_init(py, &class, text)?,
            };
            Some(PyErr::from_value(value))
        })
    }
    let (kind, text) = message.split_once(": ").unwrap_or(("", message.as_str()));
    let text = text.to_string();
    match kind {
        "TypeError" => e::PyTypeError::new_err(text),
        "KeyError" => e::PyKeyError::new_err(text),
        "IndexError" => e::PyIndexError::new_err(text),
        "OverflowError" => e::PyOverflowError::new_err(text),
        "ZeroDivisionError" => e::PyZeroDivisionError::new_err(text),
        "AttributeError" => e::PyAttributeError::new_err(text),
        "RuntimeError" => e::PyRuntimeError::new_err(text),
        "NotImplementedError" => e::PyNotImplementedError::new_err(text),
        "LookupError" => e::PyLookupError::new_err(text),
        "ArithmeticError" => e::PyArithmeticError::new_err(text),
        "UnicodeError" => e::PyUnicodeError::new_err(text),
        "ValueError" => e::PyValueError::new_err(text),
        _ => named_error(kind, &text).unwrap_or_else(|| e::PyValueError::new_err(message)),
    }
}

/// The native module, kept so `error()` can name `_unpickled_error` for pickle.
static NATIVE: pyo3::sync::PyOnceLock<Py<PyModule>> = pyo3::sync::PyOnceLock::new();

/// What unpickling (or copying) an error of an original class calls: the error `error()` raises
/// for `kind: text`.
#[pyfunction]
#[pyo3(name = "_unpickled_error")]
fn unpickled_error(py: Python<'_>, kind: &str, text: &str) -> Py<PyAny> {
    error(format!("{kind}: {text}"))
        .value(py)
        .clone()
        .into_any()
        .unbind()
}

mod py_str {
    use pyo3::prelude::*;
    use pyo3::types::PyString;

    fn lone(obj: &Bound<'_, PyAny>) -> bool {
        obj.is_instance_of::<PyString>() && obj.extract::<String>().is_err()
    }

    fn refused(name: &str) -> PyErr {
        pyo3::exceptions::PyTypeError::new_err(format!(
            "argument '{name}': str holds a lone surrogate, which a Rust String cannot hold"
        ))
    }

    #[allow(dead_code)]
    fn one(obj: &Bound<'_, PyAny>, name: &str) -> PyResult<String> {
        obj.extract::<String>()
            .map_err(|e| if lone(obj) { refused(name) } else { e })
    }

    #[allow(dead_code)]
    fn optional(obj: &Bound<'_, PyAny>, name: &str) -> PyResult<Option<String>> {
        if obj.is_none() {
            Ok(None)
        } else {
            one(obj, name).map(Some)
        }
    }

    #[allow(dead_code)]
    fn list(obj: &Bound<'_, PyAny>, name: &str) -> PyResult<Vec<String>> {
        obj.extract::<Vec<String>>().map_err(|e| {
            let holds_lone = !obj.is_instance_of::<PyString>()
                && obj
                    .try_iter()
                    .is_ok_and(|items| items.flatten().any(|x| lone(&x)));
            if holds_lone { refused(name) } else { e }
        })
    }

    pub fn one_listing(obj: &Bound<'_, PyAny>) -> PyResult<String> {
        one(obj, "listing")
    }

    pub fn one_loader(obj: &Bound<'_, PyAny>) -> PyResult<String> {
        one(obj, "loader")
    }

    pub fn one_loader_path(obj: &Bound<'_, PyAny>) -> PyResult<String> {
        one(obj, "loader_path")
    }

    pub fn one_mode(obj: &Bound<'_, PyAny>) -> PyResult<String> {
        one(obj, "mode")
    }

    pub fn one_payload(obj: &Bound<'_, PyAny>) -> PyResult<String> {
        one(obj, "payload")
    }

    pub fn one_text(obj: &Bound<'_, PyAny>) -> PyResult<String> {
        one(obj, "text")
    }

    pub fn one_value(obj: &Bound<'_, PyAny>) -> PyResult<String> {
        one(obj, "value")
    }
}

fn default_options_inner() -> Result<serde_json::Value, String> {
    let out = port::default_options()?;
    Ok(out)
}

/// `default_options`.
#[pyfunction]
#[pyo3(name = "default_options", signature = ())]
fn default_options(py: Python<'_>) -> PyResult<Py<PyAny>> {
    default_options_inner()
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn parse_hex_color_inner(value: String) -> Result<serde_json::Value, String> {
    let out = port::parse_hex_color(value)?;
    Ok(out)
}

/// `parse_hex_color`.
#[pyfunction]
#[pyo3(name = "parse_hex_color", signature = (value))]
fn parse_hex_color(
    py: Python<'_>,
    #[pyo3(from_py_with = crate::py_str::one_value)] value: String,
) -> PyResult<Py<PyAny>> {
    parse_hex_color_inner(value)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn parse_resolution_inner(value: String) -> Result<serde_json::Value, String> {
    let out = port::parse_resolution(value)?;
    Ok(out)
}

/// `parse_resolution`.
#[pyfunction]
#[pyo3(name = "parse_resolution", signature = (value))]
fn parse_resolution(
    py: Python<'_>,
    #[pyo3(from_py_with = crate::py_str::one_value)] value: String,
) -> PyResult<Py<PyAny>> {
    parse_resolution_inner(value)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn snap_resolution_inner(width: i64, height: i64) -> Result<Option<serde_json::Value>, String> {
    let out = port::snap_resolution(width, height)?;
    Ok(out)
}

/// `snap_resolution`.
#[pyfunction]
#[pyo3(name = "snap_resolution", signature = (width, height))]
fn snap_resolution(py: Python<'_>, width: i64, height: i64) -> PyResult<Py<PyAny>> {
    snap_resolution_inner(width, height)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn nest_options_inner(flat: Bound<'_, PyAny>) -> Result<serde_json::Value, String> {
    let flat: serde_json::Value = crate::pyconv::FromPy::from_py(&flat)?;
    let out = port::nest_options(flat)?;
    Ok(out)
}

/// `nest_options`.
#[pyfunction]
#[pyo3(name = "nest_options", signature = (flat))]
fn nest_options(py: Python<'_>, flat: Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
    nest_options_inner(flat)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn validate_options_inner(raw: Option<Bound<'_, PyAny>>) -> Result<serde_json::Value, String> {
    let raw: Option<serde_json::Value> = match &raw {
        None => None,
        Some(v) => Some(crate::pyconv::FromPy::from_py(v)?),
    };
    let out = port::validate_options(raw)?;
    Ok(out)
}

/// `validate_options`.
#[pyfunction]
#[pyo3(name = "validate_options", signature = (raw))]
fn validate_options(py: Python<'_>, raw: Option<Bound<'_, PyAny>>) -> PyResult<Py<PyAny>> {
    validate_options_inner(raw)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn icon_geometry_inner(
    options: Bound<'_, PyAny>,
    resolution: Bound<'_, PyAny>,
) -> Result<serde_json::Value, String> {
    let options: serde_json::Value = crate::pyconv::FromPy::from_py(&options)?;
    let resolution: serde_json::Value = crate::pyconv::FromPy::from_py(&resolution)?;
    let out = port::icon_geometry(options, resolution)?;
    Ok(out)
}

/// `icon_geometry`.
#[pyfunction]
#[pyo3(name = "icon_geometry", signature = (options, resolution))]
fn icon_geometry(
    py: Python<'_>,
    options: Bound<'_, PyAny>,
    resolution: Bound<'_, PyAny>,
) -> PyResult<Py<PyAny>> {
    icon_geometry_inner(options, resolution)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn shown_tools_inner(options: Bound<'_, PyAny>) -> Result<serde_json::Value, String> {
    let options: serde_json::Value = crate::pyconv::FromPy::from_py(&options)?;
    let out = port::shown_tools(options)?;
    Ok(out)
}

/// `shown_tools`.
#[pyfunction]
#[pyo3(name = "shown_tools", signature = (options))]
fn shown_tools(py: Python<'_>, options: Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
    shown_tools_inner(options)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn visible_tiles_inner(
    options: Bound<'_, PyAny>,
    resolution: Bound<'_, PyAny>,
) -> Result<i64, String> {
    let options: serde_json::Value = crate::pyconv::FromPy::from_py(&options)?;
    let resolution: serde_json::Value = crate::pyconv::FromPy::from_py(&resolution)?;
    let out = port::visible_tiles(options, resolution)?;
    Ok(out)
}

/// `visible_tiles`.
#[pyfunction]
#[pyo3(name = "visible_tiles", signature = (options, resolution))]
fn visible_tiles(options: Bound<'_, PyAny>, resolution: Bound<'_, PyAny>) -> PyResult<i64> {
    visible_tiles_inner(options, resolution).map_err(error)
}

fn render_theme_conf_inner(
    options: Bound<'_, PyAny>,
    resolution: Bound<'_, PyAny>,
) -> Result<String, String> {
    let options: serde_json::Value = crate::pyconv::FromPy::from_py(&options)?;
    let resolution: serde_json::Value = crate::pyconv::FromPy::from_py(&resolution)?;
    let out = port::render_theme_conf(options, resolution)?;
    Ok(out)
}

/// `render_theme_conf`.
#[pyfunction]
#[pyo3(name = "render_theme_conf", signature = (options, resolution))]
fn render_theme_conf(options: Bound<'_, PyAny>, resolution: Bound<'_, PyAny>) -> PyResult<String> {
    render_theme_conf_inner(options, resolution).map_err(error)
}

fn ellipsize_inner(
    draw: Bound<'_, PyAny>,
    text: String,
    font: Bound<'_, PyAny>,
    max_width: i64,
) -> Result<String, String> {
    let draw: serde_json::Value = crate::pyconv::FromPy::from_py(&draw)?;
    let font: serde_json::Value = crate::pyconv::FromPy::from_py(&font)?;
    let out = port::ellipsize(draw, text, font, max_width)?;
    Ok(out)
}

/// `ellipsize`.
#[pyfunction]
#[pyo3(name = "ellipsize", signature = (draw, text, font, max_width))]
fn ellipsize(
    draw: Bound<'_, PyAny>,
    #[pyo3(from_py_with = crate::py_str::one_text)] text: String,
    font: Bound<'_, PyAny>,
    max_width: i64,
) -> PyResult<String> {
    ellipsize_inner(draw, text, font, max_width).map_err(error)
}

fn hud_text_lines_inner(
    hardware: Bound<'_, PyAny>,
    options: Bound<'_, PyAny>,
) -> Result<Vec<String>, String> {
    let hardware: serde_json::Value = crate::pyconv::FromPy::from_py(&hardware)?;
    let options: serde_json::Value = crate::pyconv::FromPy::from_py(&options)?;
    let out = port::hud_text_lines(hardware, options)?;
    Ok(out)
}

/// `hud_text_lines`.
#[pyfunction]
#[pyo3(name = "hud_text_lines", signature = (hardware, options))]
fn hud_text_lines(hardware: Bound<'_, PyAny>, options: Bound<'_, PyAny>) -> PyResult<Vec<String>> {
    hud_text_lines_inner(hardware, options).map_err(error)
}

fn auto_card_order_inner(
    options: Bound<'_, PyAny>,
    detected: Option<Bound<'_, PyAny>>,
) -> Result<serde_json::Value, String> {
    let options: serde_json::Value = crate::pyconv::FromPy::from_py(&options)?;
    let detected: Option<Vec<String>> = match &detected {
        None => None,
        Some(v) => Some(
            crate::pyconv::FromPy::from_py(v)
                .map_err(|e| crate::pyconv::argument("detected", e))?,
        ),
    };
    let out = port::auto_card_order(options, detected)?;
    Ok(out)
}

/// `auto_card_order`.
#[pyfunction]
#[pyo3(name = "auto_card_order", signature = (options, detected=None))]
fn auto_card_order(
    py: Python<'_>,
    options: Bound<'_, PyAny>,
    #[pyo3(from_py_with = crate::pyconv::given)] detected: Option<Bound<'_, PyAny>>,
) -> PyResult<Py<PyAny>> {
    auto_card_order_inner(options, detected)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn parse_windows_cim_inner(payload: String) -> Result<serde_json::Value, String> {
    let out = port::parse_windows_cim(payload)?;
    Ok(out)
}

/// `parse_windows_cim`.
#[pyfunction]
#[pyo3(name = "parse_windows_cim", signature = (payload))]
fn parse_windows_cim(
    py: Python<'_>,
    #[pyo3(from_py_with = crate::py_str::one_payload)] payload: String,
) -> PyResult<Py<PyAny>> {
    parse_windows_cim_inner(payload)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn parse_linux_telemetry_inner(
    outputs: Bound<'_, PyAny>,
    files: Bound<'_, PyAny>,
) -> Result<serde_json::Value, String> {
    let outputs: serde_json::Value = crate::pyconv::FromPy::from_py(&outputs)?;
    let files: serde_json::Value = crate::pyconv::FromPy::from_py(&files)?;
    let out = port::parse_linux_telemetry(outputs, files)?;
    Ok(out)
}

/// `parse_linux_telemetry`.
#[pyfunction]
#[pyo3(name = "parse_linux_telemetry", signature = (outputs, files))]
fn parse_linux_telemetry(
    py: Python<'_>,
    outputs: Bound<'_, PyAny>,
    files: Bound<'_, PyAny>,
) -> PyResult<Py<PyAny>> {
    parse_linux_telemetry_inner(outputs, files)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn apply_hardware_overrides_inner(
    info: Bound<'_, PyAny>,
    overrides: Bound<'_, PyAny>,
) -> Result<serde_json::Value, String> {
    let info: serde_json::Value = crate::pyconv::FromPy::from_py(&info)?;
    let overrides: serde_json::Value = crate::pyconv::FromPy::from_py(&overrides)?;
    let out = port::apply_hardware_overrides(info, overrides)?;
    Ok(out)
}

/// `apply_hardware_overrides`.
#[pyfunction]
#[pyo3(name = "apply_hardware_overrides", signature = (info, overrides))]
fn apply_hardware_overrides(
    py: Python<'_>,
    info: Bound<'_, PyAny>,
    overrides: Bound<'_, PyAny>,
) -> PyResult<Py<PyAny>> {
    apply_hardware_overrides_inner(info, overrides)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn parse_linux_input_devices_inner(text: String) -> Result<serde_json::Value, String> {
    let out = port::parse_linux_input_devices(text)?;
    Ok(out)
}

/// `parse_linux_input_devices`.
#[pyfunction]
#[pyo3(name = "parse_linux_input_devices", signature = (text))]
fn parse_linux_input_devices(
    py: Python<'_>,
    #[pyo3(from_py_with = crate::py_str::one_text)] text: String,
) -> PyResult<Py<PyAny>> {
    parse_linux_input_devices_inner(text)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn parse_windows_input_devices_inner(text: String) -> Result<serde_json::Value, String> {
    let out = port::parse_windows_input_devices(text)?;
    Ok(out)
}

/// `parse_windows_input_devices`.
#[pyfunction]
#[pyo3(name = "parse_windows_input_devices", signature = (text))]
fn parse_windows_input_devices(
    py: Python<'_>,
    #[pyo3(from_py_with = crate::py_str::one_text)] text: String,
) -> PyResult<Py<PyAny>> {
    parse_windows_input_devices_inner(text)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn apply_bluetooth_policy_inner(
    options: Bound<'_, PyAny>,
    mode: String,
    devices: Option<Bound<'_, PyAny>>,
) -> Result<serde_json::Value, String> {
    let options: serde_json::Value = crate::pyconv::FromPy::from_py(&options)?;
    let devices: Option<serde_json::Value> = match &devices {
        None => None,
        Some(v) => Some(crate::pyconv::FromPy::from_py(v)?),
    };
    let out = port::apply_bluetooth_policy(options, mode, devices)?;
    Ok(out)
}

/// `apply_bluetooth_policy`.
#[pyfunction]
#[pyo3(name = "apply_bluetooth_policy", signature = (options, mode, devices))]
fn apply_bluetooth_policy(
    py: Python<'_>,
    options: Bound<'_, PyAny>,
    #[pyo3(from_py_with = crate::py_str::one_mode)] mode: String,
    devices: Option<Bound<'_, PyAny>>,
) -> PyResult<Py<PyAny>> {
    apply_bluetooth_policy_inner(options, mode, devices)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn parse_efibootmgr_inner(text: String) -> Result<Vec<serde_json::Value>, String> {
    let out = port::parse_efibootmgr(text)?;
    Ok(out)
}

/// `parse_efibootmgr`.
#[pyfunction]
#[pyo3(name = "parse_efibootmgr", signature = (text))]
fn parse_efibootmgr(
    py: Python<'_>,
    #[pyo3(from_py_with = crate::py_str::one_text)] text: String,
) -> PyResult<Py<PyAny>> {
    parse_efibootmgr_inner(text)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn parse_lsblk_inner(text: String) -> Result<serde_json::Value, String> {
    let out = port::parse_lsblk(text)?;
    Ok(out)
}

/// `parse_lsblk`.
#[pyfunction]
#[pyo3(name = "parse_lsblk", signature = (text))]
fn parse_lsblk(
    py: Python<'_>,
    #[pyo3(from_py_with = crate::py_str::one_text)] text: String,
) -> PyResult<Py<PyAny>> {
    parse_lsblk_inner(text)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn enrich_boot_entries_inner(
    entries: Bound<'_, PyAny>,
    devices: Bound<'_, PyAny>,
) -> Result<Vec<serde_json::Value>, String> {
    let entries: serde_json::Value = crate::pyconv::FromPy::from_py(&entries)?;
    let devices: serde_json::Value = crate::pyconv::FromPy::from_py(&devices)?;
    let out = port::enrich_boot_entries(entries, devices)?;
    Ok(out)
}

/// `enrich_boot_entries`.
#[pyfunction]
#[pyo3(name = "enrich_boot_entries", signature = (entries, devices))]
fn enrich_boot_entries(
    py: Python<'_>,
    entries: Bound<'_, PyAny>,
    devices: Bound<'_, PyAny>,
) -> PyResult<Py<PyAny>> {
    enrich_boot_entries_inner(entries, devices)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn icon_path_for_loader_inner(loader_path: String) -> Result<String, String> {
    let out = port::icon_path_for_loader(loader_path)?;
    Ok(out)
}

/// `icon_path_for_loader`.
#[pyfunction]
#[pyo3(name = "icon_path_for_loader", signature = (loader_path))]
fn icon_path_for_loader(
    #[pyo3(from_py_with = crate::py_str::one_loader_path)] loader_path: String,
) -> PyResult<String> {
    icon_path_for_loader_inner(loader_path).map_err(error)
}

fn update_managed_config_inner(raw: Bound<'_, PyAny>) -> Result<Vec<u8>, String> {
    let raw: Vec<u8> = crate::pyconv::FromPy::from_py(&raw)?;
    let out = port::update_managed_config(raw)?;
    Ok(out)
}

/// `update_managed_config`.
#[pyfunction]
#[pyo3(name = "update_managed_config", signature = (raw))]
fn update_managed_config(py: Python<'_>, raw: Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
    update_managed_config_inner(raw)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::into_py(v, py))
}

fn deployment_plan_to_json_inner(plan: Bound<'_, PyAny>) -> Result<String, String> {
    let plan: serde_json::Value = crate::pyconv::FromPy::from_py(&plan)?;
    let out = port::deployment_plan_to_json(plan)?;
    Ok(out)
}

/// `deployment_plan_to_json`.
#[pyfunction]
#[pyo3(name = "deployment_plan_to_json", signature = (plan))]
fn deployment_plan_to_json(plan: Bound<'_, PyAny>) -> PyResult<String> {
    deployment_plan_to_json_inner(plan).map_err(error)
}

fn find_firmware_entry_inner(listing: String, loader: String) -> Result<Option<String>, String> {
    let out = port::find_firmware_entry(listing, loader)?;
    Ok(out)
}

/// `find_firmware_entry`.
#[pyfunction]
#[pyo3(name = "find_firmware_entry", signature = (listing, loader))]
fn find_firmware_entry(
    #[pyo3(from_py_with = crate::py_str::one_listing)] listing: String,
    #[pyo3(from_py_with = crate::py_str::one_loader)] loader: String,
) -> PyResult<Option<String>> {
    find_firmware_entry_inner(listing, loader).map_err(error)
}

fn firmware_display_order_inner(listing: String) -> Result<Vec<String>, String> {
    let out = port::firmware_display_order(listing)?;
    Ok(out)
}

/// `firmware_display_order`.
#[pyfunction]
#[pyo3(name = "firmware_display_order", signature = (listing))]
fn firmware_display_order(
    #[pyo3(from_py_with = crate::py_str::one_listing)] listing: String,
) -> PyResult<Vec<String>> {
    firmware_display_order_inner(listing).map_err(error)
}

fn file_transaction_new_inner() -> Result<port::FileTransaction, String> {
    let out = port::FileTransaction::new()?;
    Ok(out)
}

fn file_transaction_copy_file_inner(
    inner: &mut port::FileTransaction,
    source: Bound<'_, PyAny>,
    target: Bound<'_, PyAny>,
    permanent_backup: Option<Bound<'_, PyAny>>,
) -> Result<(), String> {
    let source: std::path::PathBuf = crate::pyconv::FromPy::from_py(&source)?;
    let target: std::path::PathBuf = crate::pyconv::FromPy::from_py(&target)?;
    let permanent_backup: Option<std::path::PathBuf> = match &permanent_backup {
        None => None,
        Some(v) => Some(crate::pyconv::FromPy::from_py(v)?),
    };
    inner.copy_file(source, target, permanent_backup)?;
    Ok(())
}

fn file_transaction_write_bytes_inner(
    inner: &mut port::FileTransaction,
    target: Bound<'_, PyAny>,
    payload: Bound<'_, PyAny>,
    permanent_backup: Option<Bound<'_, PyAny>>,
) -> Result<(), String> {
    let target: std::path::PathBuf = crate::pyconv::FromPy::from_py(&target)?;
    let payload: Vec<u8> = crate::pyconv::FromPy::from_py(&payload)?;
    let permanent_backup: Option<std::path::PathBuf> = match &permanent_backup {
        None => None,
        Some(v) => Some(crate::pyconv::FromPy::from_py(v)?),
    };
    inner.write_bytes(target, payload, permanent_backup)?;
    Ok(())
}

fn file_transaction_rollback_inner(inner: &mut port::FileTransaction) -> Result<(), String> {
    inner.rollback()?;
    Ok(())
}

fn file_transaction_commit_inner(inner: &mut port::FileTransaction) -> Result<(), String> {
    inner.commit()?;
    Ok(())
}

/// Class `FileTransaction`.
#[pyclass(name = "FileTransaction")]
pub struct FileTransaction {
    inner: port::FileTransaction,
}

#[pymethods]
impl FileTransaction {
    #[new]
    #[pyo3(signature = ())]
    fn new() -> PyResult<Self> {
        file_transaction_new_inner()
            .map(|inner| Self { inner })
            .map_err(error)
    }

    #[pyo3(name = "copyFile", signature = (source, target, permanent_backup))]
    fn copy_file(
        &mut self,
        source: Bound<'_, PyAny>,
        target: Bound<'_, PyAny>,
        permanent_backup: Option<Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        file_transaction_copy_file_inner(&mut self.inner, source, target, permanent_backup)
            .map_err(error)
    }

    #[pyo3(name = "writeBytes", signature = (target, payload, permanent_backup))]
    fn write_bytes(
        &mut self,
        target: Bound<'_, PyAny>,
        payload: Bound<'_, PyAny>,
        permanent_backup: Option<Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        file_transaction_write_bytes_inner(&mut self.inner, target, payload, permanent_backup)
            .map_err(error)
    }

    #[pyo3(name = "rollback", signature = ())]
    fn rollback(&mut self) -> PyResult<()> {
        file_transaction_rollback_inner(&mut self.inner).map_err(error)
    }

    #[pyo3(name = "commit", signature = ())]
    fn commit(&mut self) -> PyResult<()> {
        file_transaction_commit_inner(&mut self.inner).map_err(error)
    }
}

#[cfg(feature = "python-module")]
#[pymodule]
#[pyo3(name = "_native")]
fn native_module(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let _ = crate::NATIVE.set(m.py(), m.clone().unbind());
    m.add_function(wrap_pyfunction!(crate::unpickled_error, m)?)?;
    m.add_function(wrap_pyfunction!(crate::default_options, m)?)?;
    m.add_function(wrap_pyfunction!(crate::parse_hex_color, m)?)?;
    m.add_function(wrap_pyfunction!(crate::parse_resolution, m)?)?;
    m.add_function(wrap_pyfunction!(crate::snap_resolution, m)?)?;
    m.add_function(wrap_pyfunction!(crate::nest_options, m)?)?;
    m.add_function(wrap_pyfunction!(crate::validate_options, m)?)?;
    m.add_function(wrap_pyfunction!(crate::icon_geometry, m)?)?;
    m.add_function(wrap_pyfunction!(crate::shown_tools, m)?)?;
    m.add_function(wrap_pyfunction!(crate::visible_tiles, m)?)?;
    m.add_function(wrap_pyfunction!(crate::render_theme_conf, m)?)?;
    m.add_function(wrap_pyfunction!(crate::ellipsize, m)?)?;
    m.add_function(wrap_pyfunction!(crate::hud_text_lines, m)?)?;
    m.add_function(wrap_pyfunction!(crate::auto_card_order, m)?)?;
    m.add_function(wrap_pyfunction!(crate::parse_windows_cim, m)?)?;
    m.add_function(wrap_pyfunction!(crate::parse_linux_telemetry, m)?)?;
    m.add_function(wrap_pyfunction!(crate::apply_hardware_overrides, m)?)?;
    m.add_function(wrap_pyfunction!(crate::parse_linux_input_devices, m)?)?;
    m.add_function(wrap_pyfunction!(crate::parse_windows_input_devices, m)?)?;
    m.add_function(wrap_pyfunction!(crate::apply_bluetooth_policy, m)?)?;
    m.add_function(wrap_pyfunction!(crate::parse_efibootmgr, m)?)?;
    m.add_function(wrap_pyfunction!(crate::parse_lsblk, m)?)?;
    m.add_function(wrap_pyfunction!(crate::enrich_boot_entries, m)?)?;
    m.add_function(wrap_pyfunction!(crate::icon_path_for_loader, m)?)?;
    m.add_function(wrap_pyfunction!(crate::update_managed_config, m)?)?;
    m.add_function(wrap_pyfunction!(crate::deployment_plan_to_json, m)?)?;
    m.add_function(wrap_pyfunction!(crate::find_firmware_entry, m)?)?;
    m.add_function(wrap_pyfunction!(crate::firmware_display_order, m)?)?;
    m.add_class::<crate::FileTransaction>()?;
    Ok(())
}
