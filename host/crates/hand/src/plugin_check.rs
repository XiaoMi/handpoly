use std::path::{Component, Path, PathBuf};

use hand_daemon::plugin::Plugin;
use hand_daemon::plugin_package::{build_with_layout, Layout, SCRIPT_TYPE};
use serde_json::Value;

use crate::error::CliError;
use crate::output;

#[derive(Debug)]
pub struct PluginCheck {
    pub document: PathBuf,
    pub model: String,
    pub version: Option<String>,
    pub script: PathBuf,
    pub script_bytes: u32,
    pub script_outside: bool,
    pub channels: Vec<Value>,
    pub carriers: Vec<Value>,
    pub package: Layout,
}

pub fn run(document: &Path, json: bool) -> Result<(), CliError> {
    let document = absolute(document)?;
    let plugin = Plugin::load(&document).map_err(|error| CliError::daemon(error.payload()))?;
    let (_package, layout) =
        build_with_layout(&plugin).map_err(|error| CliError::daemon(error.payload()))?;
    let reported_document = normalize(&document);
    let script = normalize(plugin.script());
    let directory = normalize(document.parent().unwrap_or_else(|| Path::new("")));
    let script_bytes = layout
        .sections
        .iter()
        .find(|section| section.kind == SCRIPT_TYPE)
        .map_or(0, |section| section.length);
    let channels = plugin
        .channels()
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(output::encode_error)?;
    let carriers = plugin
        .carriers()
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(output::encode_error)?;
    let result = PluginCheck {
        document: reported_document,
        model: plugin.model().to_owned(),
        version: plugin.version().map(str::to_owned),
        script_outside: !script.starts_with(&directory),
        script,
        script_bytes,
        channels,
        carriers,
        package: layout,
    };
    output::plugin_check(&result, json)
}

pub(crate) fn absolute(document: &Path) -> Result<PathBuf, CliError> {
    if document.is_absolute() {
        return Ok(document.to_path_buf());
    }
    std::env::current_dir()
        .map(|directory| directory.join(document))
        .map_err(|error| {
            CliError::internal(format!(
                "cannot resolve the path {}: {error}",
                document.display()
            ))
        })
}

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
        }
    }
    normalized
}
