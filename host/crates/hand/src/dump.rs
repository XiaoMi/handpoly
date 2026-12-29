use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use hand_contracts::{ErrorKind, ErrorPayload};
use hand_daemon::plugin::validate_manifest;
use hand_daemon::plugin_package::{inspect, Layout, MANIFEST_TYPE, SCRIPT_TYPE};
use hand_daemon::DiscoveryError;

use crate::error::CliError;
use crate::ipc;
use crate::output;
use crate::setup::PACKAGE_PATH;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DumpResult {
    pub hw_id: String,
    pub path: String,
    pub directory: PathBuf,
    pub document: PathBuf,
    pub script: PathBuf,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unpacked {
    pub(crate) document: Vec<u8>,
    pub(crate) script_bytes: Vec<u8>,
    pub(crate) script: PathBuf,
    pub(crate) size: u64,
}

pub(crate) fn contained(directory: &Path, declared: &str) -> Result<PathBuf, DiscoveryError> {
    let mut components = 0_usize;
    for component in Path::new(declared).components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(not_contained(
                declared,
                "every component of `script` must be an ordinary file or directory name",
            ));
        }
        components += 1;
    }
    if components == 0 {
        return Err(DiscoveryError::config_invalid(
            "the plugin document declares an empty `script`: it must name a file inside the dump \
             directory",
        ));
    }
    if Path::new(declared)
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("plugin.json"))
    {
        return Err(not_contained(
            declared,
            "that names the manifest this dump writes, so the script would overwrite it",
        ));
    }
    Ok(directory.join(declared))
}

fn not_contained(declared: &str, detail: &str) -> DiscoveryError {
    DiscoveryError::config_invalid(format!(
        "the plugin document declares `script` `{declared}`, which is not a path inside the dump \
         directory: {detail}"
    ))
}

pub(crate) fn unpack(bytes: &[u8], directory: &Path) -> Result<Unpacked, DiscoveryError> {
    let layout =
        inspect(bytes).map_err(|error| DiscoveryError::config_invalid(error.to_string()))?;
    let document = section_bytes(bytes, &layout, MANIFEST_TYPE)?.to_vec();
    let script_bytes = section_bytes(bytes, &layout, SCRIPT_TYPE)?.to_vec();
    let text = std::str::from_utf8(&document).map_err(|error| {
        DiscoveryError::config_invalid(format!("the manifest section is not UTF-8 text: {error}"))
    })?;
    let manifest = validate_manifest(&directory.join("plugin.json"), text)?;
    std::str::from_utf8(&script_bytes).map_err(|error| {
        DiscoveryError::config_invalid(format!("the script section is not UTF-8 text: {error}"))
    })?;
    let script = contained(directory, &manifest.script)?;
    Ok(Unpacked {
        document,
        script_bytes,
        script,
        size: u64::from(layout.total_bytes),
    })
}

pub fn run(to: &Path, device: Option<&str>, force: bool, json: bool) -> Result<(), CliError> {
    let directory = crate::plugin_check::absolute(to)?;
    match fs::metadata(&directory) {
        Ok(metadata) if !metadata.is_dir() => {
            return Err(CliError::new(
                ErrorKind::ConfigInvalid,
                format!(
                    "`--to` names {}, which is an existing file rather than a directory",
                    directory.display()
                ),
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(CliError::new(
                ErrorKind::ConfigInvalid,
                format!("cannot use `--to` {}: {error}", directory.display()),
            ));
        }
    }
    let file = ipc::read_board_file(device, PACKAGE_PATH)?;
    let unpacked = unpack(&file.bytes, &directory).map_err(|error| refused(&file.hw_id, error))?;
    let document = directory.join("plugin.json");
    if !force {
        for target in [&document, &unpacked.script] {
            if exists(target) {
                return Err(CliError::new(
                    ErrorKind::ConfigInvalid,
                    format!("cannot write {}: the file exists", target.display()),
                )
                .with_hint("re-run with `--force` to replace both files"));
            }
        }
    }
    let parent = unpacked.script.parent().unwrap_or(&directory);
    fs::create_dir_all(parent).map_err(|error| write_failure(parent, &error))?;
    fs::write(&unpacked.script, &unpacked.script_bytes)
        .map_err(|error| write_failure(&unpacked.script, &error))?;
    fs::write(&document, &unpacked.document).map_err(|error| write_failure(&document, &error))?;
    output::device_dump(
        &DumpResult {
            hw_id: file.hw_id,
            path: file.path,
            directory,
            document,
            script: unpacked.script,
            size: unpacked.size,
        },
        json,
    )
}

fn refused(hw_id: &str, error: DiscoveryError) -> CliError {
    CliError::daemon(ErrorPayload {
        kind: error.kind,
        message: format!(
            "cannot dump {PACKAGE_PATH} from board {hw_id}: {}",
            error.message
        ),
        hint: error.hint,
    })
}

fn write_failure(path: &Path, error: &io::Error) -> CliError {
    CliError::new(
        ErrorKind::ConfigInvalid,
        format!("cannot write {}: {error}", path.display()),
    )
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn section_bytes<'a>(
    bytes: &'a [u8],
    layout: &Layout,
    kind: u32,
) -> Result<&'a [u8], DiscoveryError> {
    let section = layout
        .sections
        .iter()
        .find(|section| section.kind == kind)
        .ok_or_else(|| DiscoveryError {
            kind: ErrorKind::Internal,
            message: format!("the package reader accepted no section of type {kind}"),
            hint: None,
        })?;
    let start = section.offset as usize;
    Ok(&bytes[start..start + section.length as usize])
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use hand_contracts::ErrorKind;
    use hand_test_support::fixtures::package;

    use super::{contained, unpack};

    /// The path rule's whole table: only ordinary components are accepted, the
    /// manifest's own name is refused under ASCII case folding, and an accepted
    /// declaration resolves inside the dump directory.
    #[test]
    fn contained_accepts_only_a_relative_script_below_the_dump_directory() {
        let directory = Path::new("out");
        assert_eq!(
            contained(directory, "x.py").expect("a plain file name"),
            PathBuf::from("out").join("x.py")
        );
        assert_eq!(
            contained(directory, "bin/x.py").expect("a nested script"),
            PathBuf::from("out").join("bin").join("x.py")
        );

        let refused: &[&str] = &[
            "../x.py",
            "/x.py",
            ".",
            "a/../x.py",
            "plugin.json",
            "PLUGIN.JSON",
            "",
            #[cfg(windows)]
            "C:x.py",
        ];
        for declared in refused {
            let error = contained(directory, declared)
                .expect_err("a script outside the dump directory is refused");
            assert_eq!(
                error.kind,
                ErrorKind::ConfigInvalid,
                "{declared}: {error:?}"
            );
            if declared.is_empty() {
                assert!(
                    error.message.contains("empty `script`"),
                    "an empty declaration is its own rule: {error:?}"
                );
            } else {
                assert!(
                    error.message.contains(declared),
                    "{declared}: the failure names the declared value: {error:?}"
                );
            }
        }

        #[cfg(unix)]
        assert_eq!(
            contained(directory, "C:x.py").expect("an ordinary Unix file name"),
            PathBuf::from("out").join("C:x.py")
        );
    }

    /// The script section is judged as the loader judges a script file: bytes that
    /// are not UTF-8 text are refused before anything could be written, and the
    /// section is never parsed or executed.
    #[test]
    fn unpack_refuses_a_script_section_that_is_not_utf8() {
        let directory = std::env::temp_dir().join("hand-dump-unit-non-utf8");
        let manifest = br#"{"model":"lock","script":"actions.py"}"#;
        let package = package(&[(1, manifest), (2, b"print('\xff\xfe')\n"), (3, b"\x80")]);
        let error = unpack(&package, &directory).expect_err("a script section must be UTF-8 text");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error:?}");
        assert!(
            error.message.contains("script section is not UTF-8"),
            "the failure names the rule: {error:?}"
        );
    }

    /// The package `device setup` publishes and `device dump` writes carry the
    /// document's `carriers` member byte for byte: the manifest section is the
    /// document's exact bytes, and the dump writes them unchanged. Rebuilding the
    /// package from the dump reproduces the published bytes, channel section
    /// included, because the section is a pure function of the manifest.
    #[test]
    fn unpack_round_trips_a_carriers_document_byte_for_byte() {
        let source =
            std::env::temp_dir().join(format!("hand-dump-carriers-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&source);
        std::fs::create_dir_all(&source).expect("a source directory");
        let document = source.join("plugin.json");
        let carriers_document = concat!(
            r#"{"model":"lock","script":"actions.py","channels":[],"#,
            r#""carriers":[{"channel":"serial:4","device":"board","#,
            r#""peripheral":"uart","tx":4,"rx":5}]}"#
        );
        std::fs::write(&document, carriers_document).expect("a document");
        std::fs::write(source.join("actions.py"), "import time\n").expect("a script");

        let prepared = hand_daemon::channel::config::prepare(&document)
            .expect("a document with carriers is publishable");
        let directory =
            std::env::temp_dir().join(format!("hand-dump-carriers-out-{}", std::process::id()));
        let unpacked = unpack(prepared.package(), &directory).expect("the published package dumps");
        assert_eq!(
            unpacked.document,
            carriers_document.as_bytes(),
            "the dump writes the document byte for byte"
        );
        let text = std::str::from_utf8(&unpacked.document).expect("the manifest is text");
        let manifest = hand_daemon::plugin::validate_manifest(&directory.join("plugin.json"), text)
            .expect("the dumped document validates");
        assert_eq!(manifest.carriers.len(), 1);
        assert_eq!(manifest.carriers[0].channel, "serial:4");
        let hand_daemon::plugin::CarrierDevice::Board { peripheral, tx, rx } =
            &manifest.carriers[0].device
        else {
            panic!("the dumped carrier is the board one");
        };
        assert_eq!(*peripheral, hand_daemon::plugin::CarrierPeripheral::Uart);
        assert_eq!((*tx, *rx), (4, 5));

        std::fs::create_dir_all(&directory).expect("the dump directory");
        std::fs::write(directory.join("plugin.json"), &unpacked.document)
            .expect("the document is dumped");
        std::fs::write(&unpacked.script, &unpacked.script_bytes).expect("the script is dumped");
        let rebuilt = hand_daemon::plugin_package::build_with_layout(
            &hand_daemon::plugin::Plugin::load(&directory.join("plugin.json"))
                .expect("the export loads"),
        )
        .expect("the export rebuilds");
        assert_eq!(
            rebuilt.0,
            prepared.package(),
            "the package rebuilt from the dump equals the published bytes"
        );

        let _ = std::fs::remove_dir_all(&source);
        let _ = std::fs::remove_dir_all(&directory);
    }
}
