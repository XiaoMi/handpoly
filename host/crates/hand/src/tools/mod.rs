//! Private executable lookup for `hand download`.
//!
//! Explicit paths keep their spelling and execution base. Bare names search the
//! running Hand installation's one-level `tools` layout before the caller's PATH;
//! lookup never mutates the environment or retries after selecting a file.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use hand_contracts::ErrorKind;

use crate::error::CliError;
use crate::sys;

/// The executable selected for one rendered download command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedExecutable {
    /// The path passed to process creation.
    pub(crate) path: PathBuf,
    source: Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Explicit,
    Bundled,
    Path,
}

impl ResolvedExecutable {
    /// Recovery advice appropriate to the source selected before process startup.
    pub(crate) fn startup_hint(&self) -> &'static str {
        match self.source {
            Source::Bundled => {
                "repair the paired Hand tools installation or provide an explicit executable path"
            }
            Source::Explicit | Source::Path => {
                "check the selected executable or provide another explicit executable path"
            }
        }
    }

    /// The candidate's own native parent, without a second canonicalization;
    /// `None` when there is no parent or an empty one.
    pub(crate) fn tool_directory(&self) -> Option<&OsStr> {
        let parent = self.path.parent()?;
        (!parent.as_os_str().is_empty()).then_some(parent.as_os_str())
    }
}

/// Resolve a rendered executable without changing its inherited environment.
///
/// Explicit paths bypass name lookup. Bare names use the current installation's
/// direct package files before the PATH directories in their configured order.
///
/// # Errors
/// Returns `config-invalid` when installation discovery fails or no usable
/// executable is found. Once a path is selected, startup errors are reported by
/// the caller and do not trigger another lookup.
pub(crate) fn resolve(program: &str) -> Result<ResolvedExecutable, CliError> {
    let requested = OsStr::new(program);
    if sys::is_explicit_program(requested) {
        return Ok(ResolvedExecutable {
            path: PathBuf::from(requested),
            source: Source::Explicit,
        });
    }

    let executable = std::env::current_exe().map_err(|error| {
        resolution_error(
            program,
            "cannot determine the running Hand executable",
            &error.to_string(),
        )
    })?;
    let executable = fs::canonicalize(&executable).map_err(|error| {
        resolution_error(
            program,
            &format!(
                "cannot resolve the running Hand executable {}",
                executable.display()
            ),
            &error.to_string(),
        )
    })?;
    resolve_bare_with_install_dir(
        requested,
        &executable,
        std::env::var_os("PATH").as_deref(),
        std::env::current_dir,
    )
}

#[cfg(test)]
fn resolve_with_inputs(
    program: &OsStr,
    executable: &Path,
    path: Option<&OsStr>,
    working_directory: impl FnMut() -> io::Result<PathBuf>,
) -> Result<ResolvedExecutable, CliError> {
    if sys::is_explicit_program(program) {
        return Ok(ResolvedExecutable {
            path: PathBuf::from(program),
            source: Source::Explicit,
        });
    }

    let executable = fs::canonicalize(executable).map_err(|error| {
        resolution_error(
            &program.to_string_lossy(),
            &format!(
                "cannot resolve the running Hand executable {}",
                executable.display()
            ),
            &error.to_string(),
        )
    })?;
    resolve_bare_with_install_dir(program, &executable, path, working_directory)
}

fn resolve_bare_with_install_dir(
    program: &OsStr,
    executable: &Path,
    path: Option<&OsStr>,
    mut resolve_working_directory: impl FnMut() -> io::Result<PathBuf>,
) -> Result<ResolvedExecutable, CliError> {
    let filename = sys::executable_filename(program);
    let install_directory = executable.parent().ok_or_else(|| {
        resolution_error(
            &program.to_string_lossy(),
            &format!(
                "the running Hand executable {} has no parent directory",
                executable.display()
            ),
            "the executable path has no parent",
        )
    })?;
    let tools_directory = install_directory.join("tools");
    if let Some(candidate) = bundled_candidate(program, &filename, &tools_directory)? {
        return Ok(ResolvedExecutable {
            path: candidate,
            source: Source::Bundled,
        });
    }

    let mut working_directory = None;
    let mut path_causes = Vec::new();
    if let Some(path) = path {
        for directory in std::env::split_paths(path) {
            let directory = if directory.is_absolute() {
                directory
            } else if is_drive_relative(&directory) {
                std::path::absolute(&directory).map_err(|error| {
                    resolution_error(
                        &program.to_string_lossy(),
                        &format!("cannot resolve PATH entry {}", directory.display()),
                        &error.to_string(),
                    )
                })?
            } else {
                let base = if let Some(base) = &working_directory {
                    base
                } else {
                    working_directory.insert(resolve_working_directory().map_err(|error| {
                        resolution_error(
                            &program.to_string_lossy(),
                            "cannot resolve the working directory for PATH lookup",
                            &error.to_string(),
                        )
                    })?)
                };
                base.join(directory)
            };
            let candidate = directory.join(&filename);
            match fs::metadata(&candidate) {
                Ok(metadata) if sys::is_path_executable(&metadata) => {
                    return Ok(ResolvedExecutable {
                        path: candidate,
                        source: Source::Path,
                    });
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => path_causes.push(format!("{}: {error}", candidate.display())),
            }
        }
    }

    let mut message = format!(
        "cannot find download program `{}`: neither the paired tools directory {} nor PATH provided a usable native executable",
        program.to_string_lossy(),
        tools_directory.display()
    );
    if !path_causes.is_empty() {
        message.push_str("; PATH lookup errors: ");
        message.push_str(&path_causes.join("; "));
    }
    Err(CliError::new(ErrorKind::ConfigInvalid, message).with_hint(
        "repair the Hand tools installation, install the program in PATH, or provide an explicit executable path",
    ))
}

/// Whether a configured PATH entry names a drive-relative path such as `C:tools`.
///
/// Such an entry carries a prefix but no root, so it is not absolute and yet must
/// not be joined onto the process working directory: it belongs to the named
/// drive. Unix has no prefix components, so a colon stays an ordinary name there.
fn is_drive_relative(directory: &Path) -> bool {
    !directory.is_absolute()
        && matches!(
            directory.components().next(),
            Some(std::path::Component::Prefix(_))
        )
}

/// Find a unique direct package candidate, or report an installation-layout fault.
fn bundled_candidate(
    program: &OsStr,
    filename: &OsStr,
    tools_directory: &Path,
) -> Result<Option<PathBuf>, CliError> {
    let metadata = match fs::metadata(tools_directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(resolution_error(
                &program.to_string_lossy(),
                &format!(
                    "cannot inspect paired tools location {}",
                    tools_directory.display()
                ),
                &error.to_string(),
            ));
        }
    };
    if !metadata.is_dir() {
        return Err(resolution_error(
            &program.to_string_lossy(),
            &format!(
                "paired tools location {} is not a directory",
                tools_directory.display()
            ),
            "expected a directory containing package directories",
        ));
    }

    let packages = fs::read_dir(tools_directory).map_err(|error| {
        resolution_error(
            &program.to_string_lossy(),
            &format!(
                "cannot enumerate paired tools location {}",
                tools_directory.display()
            ),
            &error.to_string(),
        )
    })?;
    let mut candidates = Vec::new();
    for package in packages {
        let package = package.map_err(|error| {
            resolution_error(
                &program.to_string_lossy(),
                &format!(
                    "cannot enumerate paired tools location {}",
                    tools_directory.display()
                ),
                &error.to_string(),
            )
        })?;
        let package_path = package.path();
        let package_metadata = match fs::metadata(&package_path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(resolution_error(
                    &program.to_string_lossy(),
                    &format!("cannot inspect package entry {}", package_path.display()),
                    &error.to_string(),
                ));
            }
        };
        if !package_metadata.is_dir() {
            continue;
        }

        let candidate = package_path.join(filename);
        match fs::metadata(&candidate) {
            Ok(metadata) if metadata.is_file() => candidates.push(candidate),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(resolution_error(
                    &program.to_string_lossy(),
                    &format!("cannot inspect bundled candidate {}", candidate.display()),
                    &error.to_string(),
                ));
            }
        }
    }
    candidates.sort();
    match candidates.as_slice() {
        [] => Ok(None),
        [only] => Ok(Some(only.clone())),
        several => {
            let paths = several
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            Err(CliError::new(
                ErrorKind::ConfigInvalid,
                format!(
                    "download program `{}` is ambiguous in paired tools location {}: {paths}",
                    program.to_string_lossy(),
                    tools_directory.display()
                ),
            )
            .with_hint(
                "remove the duplicate bundled executable or provide an explicit executable path",
            ))
        }
    }
}

/// A resolver failure with the requested command, affected path and cause.
fn resolution_error(program: &str, location: &str, cause: &str) -> CliError {
    CliError::new(
        ErrorKind::ConfigInvalid,
        format!("cannot resolve download program `{program}`: {location}: {cause}"),
    )
    .with_hint("repair the Hand tools installation or provide an explicit executable path")
}

#[cfg(test)]
mod tests;
