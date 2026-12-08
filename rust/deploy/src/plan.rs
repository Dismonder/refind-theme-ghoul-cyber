//! The privileged deployment plan as it crosses from the invoking user to root (JSON).

use crate::adapt::{self, BootTarget, DeploymentPlan};
use crate::files::{self, ImageVerifier};
use crate::linux::{check_extra_tool, validate_source_icon};
use crate::refind::find_refind_dir;
use crate::sys::{Result, System, ThemeError, io_text};
use crate::util::{py_repr, resolve};
use serde_json::Value;
use std::path::PathBuf;

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// `value[key]` with the exceptions Python raises (their text is what the user sees).
pub(crate) fn subscript<'a>(value: &'a Value, key: &str) -> std::result::Result<&'a Value, String> {
    match value {
        Value::Object(map) => map.get(key).ok_or_else(|| py_repr(key)),
        Value::Array(_) => Err("list indices must be integers or slices, not str".into()),
        Value::String(_) => Err("string indices must be integers, not 'str'".into()),
        other => Err(format!(
            "'{}' object is not subscriptable",
            type_name(other)
        )),
    }
}

/// `for item in value`.
fn iterate(value: &Value) -> std::result::Result<Vec<Value>, String> {
    match value {
        Value::Array(items) => Ok(items.clone()),
        Value::Object(map) => Ok(map.keys().map(|k| Value::String(k.clone())).collect()),
        Value::String(text) => Ok(text.chars().map(|c| Value::String(c.to_string())).collect()),
        other => Err(format!("'{}' object is not iterable", type_name(other))),
    }
}

/// `str(value)`.
fn py_str(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        other => other.to_string(),
    }
}

/// `Path(value)`.
fn path_of(value: &Value) -> std::result::Result<PathBuf, String> {
    match value {
        Value::String(s) => Ok(PathBuf::from(s)),
        other => Err(format!(
            "expected str, bytes or os.PathLike object, not {}",
            type_name(other)
        )),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::Bool(true) => true,
    }
}

fn id_of(value: Option<&Value>, name: &str) -> std::result::Result<Option<u32>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| format!("{name} must be an integer")),
    }
}

/// Parsing only: what `deployment_plan_from_json(validate=False)` does.
fn parse_plan(payload: &str) -> Result<DeploymentPlan> {
    let invalid =
        |why: String| ThemeError::new(format!("invalid privileged deployment plan: {why}"));
    let data: Value = serde_json::from_str(payload).map_err(|e| invalid(e.to_string()))?;
    let mut targets = Vec::new();
    for item in iterate(subscript(&data, "targets").map_err(&invalid)?).map_err(&invalid)? {
        let field = |key: &str| subscript(&item, key).map_err(&invalid);
        let role = py_str(field("role")?);
        let source_icon = path_of(field("source_icon")?).map_err(&invalid)?;
        let device = py_str(field("device")?);
        let partuuid = py_str(field("partuuid")?);
        let loader_path = py_str(field("loader_path")?);
        let mount_point = match item.get("mount_point") {
            Some(v) if truthy(v) => Some(path_of(v).map_err(&invalid)?),
            _ => None,
        };
        targets.push(BootTarget {
            role,
            source_icon,
            device,
            partuuid,
            loader_path,
            mount_point,
        });
    }
    let theme_source =
        path_of(subscript(&data, "theme_source").map_err(&invalid)?).map_err(&invalid)?;
    let refind_dir =
        path_of(subscript(&data, "refind_dir").map_err(&invalid)?).map_err(&invalid)?;
    let invoking_uid = id_of(data.get("invoking_uid"), "invoking_uid").map_err(&invalid)?;
    let invoking_gid = id_of(data.get("invoking_gid"), "invoking_gid").map_err(&invalid)?;
    let mut tools = Vec::new();
    if let Some(raw) = data.get("tools") {
        for pair in iterate(raw).map_err(&invalid)? {
            let items = match &pair {
                Value::Array(items) => items.clone(),
                other => {
                    return Err(invalid(format!(
                        "cannot unpack non-iterable {} object",
                        type_name(other)
                    )));
                }
            };
            if items.len() < 2 {
                return Err(invalid(format!(
                    "not enough values to unpack (expected 2, got {})",
                    items.len()
                )));
            }
            if items.len() > 2 {
                return Err(invalid("too many values to unpack (expected 2)".into()));
            }
            tools.push((py_str(&items[0]), py_str(&items[1])));
        }
    }
    for (source, dest) in &tools {
        check_extra_tool(source, dest)?;
    }
    Ok(DeploymentPlan {
        theme_source,
        refind_dir,
        targets,
        invoking_uid,
        invoking_gid,
        tools,
    })
}

/// `deployment_plan_from_json`. With `validate`, the theme, the rEFInd directory, the roles, the
/// devices and the icons are checked and returned resolved.
pub fn deployment_plan_from_json(
    sys: &dyn System,
    payload: &str,
    validate: bool,
    verifier: Option<&dyn ImageVerifier>,
) -> Result<DeploymentPlan> {
    let plan = parse_plan(payload)?;
    if !validate {
        return Ok(plan);
    }
    let theme_source = resolve(&plan.theme_source);
    let cannot = |why: String| ThemeError::new(format!("cannot validate deployment theme: {why}"));
    let raw =
        std::fs::read(theme_source.join("install-state.json")).map_err(|e| cannot(io_text(&e)))?;
    let state: Value = serde_json::from_slice(&raw).map_err(|e| cannot(e.to_string()))?;
    let wanted = subscript(&state, "resolution").map_err(&cannot)?;
    let resolution = adapt::parse_resolution(&py_str(wanted)).map_err(|e| cannot(e.message))?;
    files::validate_theme(&theme_source, resolution, verifier)?;
    let refind_dir = find_refind_dir(sys, Some(&plan.refind_dir), &[])?;
    // no targets is valid (Linux-only PC, other distro): only the theme is installed
    if plan
        .targets
        .iter()
        .any(|t| !matches!(t.role.as_str(), "win_dev" | "win_game" | "cachyos"))
    {
        return Err(ThemeError::new(
            "deployment plan must contain valid boot roles",
        ));
    }
    let mut validated = Vec::new();
    for target in &plan.targets {
        adapt::icon_path_for_loader(&target.loader_path)?;
        if !target.device.starts_with("/dev/") {
            return Err(ThemeError::new(format!(
                "unsafe block device in plan: {}",
                py_repr(&target.device)
            )));
        }
        if target.partuuid.is_empty() || target.partuuid.contains('\0') {
            return Err(ThemeError::new(
                "deployment plan contains an invalid PARTUUID",
            ));
        }
        validated.push(BootTarget {
            source_icon: validate_source_icon(&theme_source, &target.source_icon)?,
            mount_point: target.mount_point.as_deref().map(resolve),
            ..target.clone()
        });
    }
    Ok(DeploymentPlan {
        theme_source,
        refind_dir,
        targets: validated,
        ..plan
    })
}
