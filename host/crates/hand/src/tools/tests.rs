use super::{resolve_with_inputs, ResolvedExecutable, Source};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let id = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("hand-tools-resolver-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).expect("create isolated resolver test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn file(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create test file parent");
        }
        fs::write(path, b"native test candidate").expect("write test candidate");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            fs::set_permissions(path, fs::Permissions::from_mode(0o755))
                .expect("make candidate executable");
        }
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove isolated resolver test directory");
    }
}

fn install(directory: &TestDirectory) -> (PathBuf, PathBuf) {
    let installation = directory.path().join("install");
    fs::create_dir_all(&installation).expect("create installation");
    let executable = installation.join(if cfg!(windows) { "hand.exe" } else { "hand" });
    fs::write(&executable, b"hand executable placeholder").expect("write executable placeholder");
    (installation, executable)
}

fn resolve(
    program: &str,
    executable: &Path,
    path: Option<&OsStr>,
    working_directory: &Path,
) -> Result<ResolvedExecutable, crate::error::CliError> {
    resolve_with_inputs(OsStr::new(program), executable, path, || {
        Ok(working_directory.to_path_buf())
    })
}

#[test]
fn explicit_paths_bypass_lookup_and_keep_literal_spelling() {
    let directory = TestDirectory::new();
    let (_installation, executable) = install(&directory);
    let relative = PathBuf::from("./custom/../program");
    let resolved = resolve(
        relative.to_str().unwrap(),
        &executable,
        None,
        directory.path(),
    )
    .expect("explicit relative path should bypass lookup");
    assert_eq!(resolved.path, relative);
    assert_eq!(resolved.source, Source::Explicit);

    for spelling in [".", ".."] {
        let resolved = resolve(spelling, &executable, None, directory.path())
            .expect("dot paths should bypass name lookup");
        assert_eq!(resolved.path, PathBuf::from(spelling));
        assert_eq!(resolved.source, Source::Explicit);
    }

    let nested = PathBuf::from("custom/program");
    let resolved = resolve(
        nested.to_str().unwrap(),
        &executable,
        None,
        directory.path(),
    )
    .expect("native-separator path should bypass name lookup");
    assert_eq!(resolved.path, nested);
    assert_eq!(resolved.source, Source::Explicit);

    let absolute = directory.path().join("absolute-program");
    let resolved = resolve(
        absolute.to_str().unwrap(),
        &executable,
        None,
        directory.path(),
    )
    .expect("absolute path should bypass lookup");
    assert_eq!(resolved.path, absolute);
    assert_eq!(resolved.source, Source::Explicit);
}

#[test]
fn bare_names_are_distinct_from_native_paths_and_filename_rules_are_native() {
    assert!(!crate::sys::is_explicit_program(OsStr::new("probe-rs")));
    assert!(crate::sys::is_explicit_program(OsStr::new(".")));
    assert!(crate::sys::is_explicit_program(OsStr::new("..")));
    assert_eq!(
        crate::sys::executable_filename(OsStr::new("probe-rs")),
        OsString::from(if cfg!(windows) {
            "probe-rs.exe"
        } else {
            "probe-rs"
        })
    );
    #[cfg(windows)]
    {
        assert!(crate::sys::is_explicit_program(OsStr::new(
            r"custom\probe-rs"
        )));
        assert!(crate::sys::is_explicit_program(OsStr::new(
            r"C:tools\probe-rs"
        )));
        assert_eq!(
            crate::sys::executable_filename(OsStr::new("probe-rs.exe")),
            OsString::from("probe-rs.exe")
        );
        let prefixed = resolve(
            r"C:tools\probe-rs",
            Path::new("unused-hand.exe"),
            None,
            Path::new("."),
        )
        .expect("native-prefixed path should bypass installation discovery");
        assert_eq!(prefixed.path, PathBuf::from(r"C:tools\probe-rs"));
    }
    #[cfg(unix)]
    {
        assert!(crate::sys::is_explicit_program(OsStr::new("./probe-rs")));
        assert!(crate::sys::is_explicit_program(OsStr::new(
            "custom/probe-rs"
        )));
    }
}

#[test]
fn one_level_bundle_wins_independently_of_opaque_package_names() {
    let directory = TestDirectory::new();
    let (installation, executable) = install(&directory);
    let filename = crate::sys::executable_filename(OsStr::new("probe-rs"));
    let candidate = installation
        .join("tools")
        .join("renamed-opaque-package")
        .join(&filename);
    directory.file(&candidate);
    let path_directory = directory.path().join("path-first");
    let path_candidate = path_directory.join(&filename);
    directory.file(&path_candidate);

    let resolved = resolve(
        "probe-rs",
        &executable,
        Some(path_directory.as_os_str()),
        directory.path(),
    )
    .expect("the unique bundled executable should be selected");
    assert_eq!(resolved.path, fs::canonicalize(candidate).unwrap());
    assert_eq!(resolved.source, Source::Bundled);
}

#[test]
fn a_bundle_match_does_not_require_a_working_directory_for_path_fallback() {
    let directory = TestDirectory::new();
    let (installation, executable) = install(&directory);
    let candidate = installation
        .join("tools")
        .join("opaque")
        .join(crate::sys::executable_filename(OsStr::new("probe-rs")));
    directory.file(&candidate);

    let resolved = super::resolve_with_inputs(OsStr::new("probe-rs"), &executable, None, || {
        Err(std::io::Error::other("working directory unavailable"))
    })
    .expect("the bundle wins without consulting the PATH working directory");
    assert_eq!(resolved.path, fs::canonicalize(candidate).unwrap());
    assert_eq!(resolved.source, Source::Bundled);
}

#[test]
fn unset_path_does_not_require_or_infer_a_working_directory() {
    let directory = TestDirectory::new();
    let (_installation, executable) = install(&directory);

    let error = super::resolve_with_inputs(OsStr::new("probe-rs"), &executable, None, || {
        Err(std::io::Error::other("working directory unavailable"))
    })
    .expect_err("unset PATH has no entries to resolve");
    assert!(error
        .payload()
        .message
        .contains("neither the paired tools directory"));
}

#[test]
fn nested_resources_and_non_file_bundle_candidates_are_ignored() {
    let directory = TestDirectory::new();
    let (installation, executable) = install(&directory);
    let filename = crate::sys::executable_filename(OsStr::new("probe-rs"));
    let package = installation.join("tools").join("opaque");
    fs::create_dir_all(package.join("targets").join(&filename))
        .expect("create nested resource directory");
    fs::create_dir_all(package.join(&filename)).expect("create directory candidate");

    let path_directory = directory.path().join("path");
    let path_candidate = path_directory.join(&filename);
    directory.file(&path_candidate);
    let resolved = resolve(
        "probe-rs",
        &executable,
        Some(path_directory.as_os_str()),
        directory.path(),
    )
    .expect("nested or directory candidates are not bundle executables");
    assert_eq!(resolved.path, path_candidate);
    assert_eq!(resolved.source, Source::Path);
}

#[test]
fn duplicate_bundle_matches_fail_in_sorted_order() {
    let directory = TestDirectory::new();
    let (installation, executable) = install(&directory);
    let filename = crate::sys::executable_filename(OsStr::new("probe-rs"));
    let first = installation.join("tools").join("z-package").join(&filename);
    let second = installation.join("tools").join("a-package").join(&filename);
    directory.file(&first);
    directory.file(&second);

    let error = resolve("probe-rs", &executable, None, directory.path())
        .expect_err("duplicate candidates must fail closed");
    let message = &error.payload().message;
    assert!(message.contains("ambiguous"), "{message}");
    assert!(message.find("a-package").unwrap() < message.find("z-package").unwrap());
    assert_eq!(
        error.payload().kind,
        hand_contracts::ErrorKind::ConfigInvalid
    );
    assert!(error
        .payload()
        .hint
        .as_deref()
        .unwrap()
        .contains("remove the duplicate"));
}

#[test]
fn file_at_tools_location_is_a_discovery_error_not_an_absent_bundle() {
    let directory = TestDirectory::new();
    let (installation, executable) = install(&directory);
    fs::write(installation.join("tools"), b"not a directory").expect("occupy tools path");
    let path_directory = directory.path().join("path");
    let candidate = path_directory.join(crate::sys::executable_filename(OsStr::new("probe-rs")));
    directory.file(&candidate);

    let error = resolve(
        "probe-rs",
        &executable,
        Some(path_directory.as_os_str()),
        directory.path(),
    )
    .expect_err("invalid bundle layout must not fall back");
    assert!(error.payload().message.contains("not a directory"));
    assert!(error.payload().message.contains("expected a directory"));
    assert!(error.payload().message.contains("tools"));
    assert!(error
        .payload()
        .hint
        .as_deref()
        .unwrap()
        .contains("explicit executable path"));
}

#[test]
fn path_search_is_ordered_and_returns_an_absolute_selected_path() {
    let directory = TestDirectory::new();
    let (_installation, executable) = install(&directory);
    let filename = crate::sys::executable_filename(OsStr::new("probe-rs"));
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    let first_candidate = first.join(&filename);
    directory.file(&first_candidate);
    directory.file(&second.join(&filename));
    let paths = std::env::join_paths([&first, &second]).expect("join native PATH entries");

    let resolved = resolve("probe-rs", &executable, Some(&paths), directory.path())
        .expect("first usable PATH candidate should win");
    assert_eq!(resolved.path, first_candidate);
    assert!(resolved.path.is_absolute());
    assert_eq!(resolved.source, Source::Path);
}

#[test]
fn missing_and_non_file_path_entries_are_skipped_and_unset_path_stays_unset() {
    let directory = TestDirectory::new();
    let (_installation, executable) = install(&directory);
    let filename = crate::sys::executable_filename(OsStr::new("probe-rs"));
    let non_file_directory = directory.path().join("not-file");
    fs::create_dir_all(non_file_directory.join(&filename)).expect("create directory candidate");
    let later = directory.path().join("later");
    let candidate = later.join(&filename);
    directory.file(&candidate);
    let paths = std::env::join_paths([
        directory.path().join("missing"),
        non_file_directory.clone(),
        later.clone(),
    ])
    .expect("join native PATH entries");
    assert_eq!(
        resolve("probe-rs", &executable, Some(&paths), directory.path())
            .expect("later file should be eligible")
            .path,
        candidate
    );
    let error = resolve("probe-rs", &executable, None, directory.path())
        .expect_err("unset PATH supplies no fallback");
    assert!(error.payload().message.contains("`probe-rs`"));
    assert!(error
        .payload()
        .message
        .contains("neither the paired tools directory"));
    let installation = fs::canonicalize(directory.path().join("install"))
        .expect("canonical installation directory");
    assert!(error
        .payload()
        .message
        .contains(&installation.join("tools").display().to_string()));
    assert!(error
        .payload()
        .hint
        .as_deref()
        .unwrap()
        .contains("explicit executable path"));
}

#[test]
fn working_and_hand_directories_are_not_implicit_search_locations() {
    let directory = TestDirectory::new();
    let (installation, executable) = install(&directory);
    let filename = crate::sys::executable_filename(OsStr::new("probe-rs"));
    directory.file(&directory.path().join(&filename));
    directory.file(&installation.join(&filename));

    let error = resolve("probe-rs", &executable, None, directory.path())
        .expect_err("local files are not searched when PATH is unset");
    assert!(error
        .payload()
        .message
        .contains("neither the paired tools directory"));
}

#[test]
fn explicitly_configured_empty_path_entry_uses_the_supplied_working_directory() {
    let directory = TestDirectory::new();
    let (_installation, executable) = install(&directory);
    let candidate = directory
        .path()
        .join(crate::sys::executable_filename(OsStr::new("probe-rs")));
    directory.file(&candidate);
    let path = std::env::join_paths([OsString::new()]).expect("join empty PATH entry");

    let resolved = resolve("probe-rs", &executable, Some(&path), directory.path())
        .expect("configured empty PATH entry should keep its native local meaning");
    assert_eq!(resolved.path, candidate);
    assert_eq!(resolved.source, Source::Path);
}

#[test]
fn explicitly_configured_relative_path_entry_uses_the_supplied_working_directory() {
    let directory = TestDirectory::new();
    let (_installation, executable) = install(&directory);
    let local = directory.path().join("local-tools");
    let candidate = local.join(crate::sys::executable_filename(OsStr::new("probe-rs")));
    directory.file(&candidate);
    let path =
        std::env::join_paths([OsString::from("local-tools")]).expect("join relative PATH entry");

    let resolved = resolve("probe-rs", &executable, Some(&path), directory.path())
        .expect("explicit relative PATH directory should participate");
    assert_eq!(resolved.path, candidate);
    assert!(resolved.path.is_absolute());
}

#[test]
fn working_directory_is_lazily_cached_once_across_relative_path_entries() {
    let directory = TestDirectory::new();
    let (_installation, executable) = install(&directory);
    let filename = crate::sys::executable_filename(OsStr::new("probe-rs"));
    let absolute_missing = directory.path().join("missing-absolute");
    let only_absolute =
        std::env::join_paths([absolute_missing.as_os_str()]).expect("join absolute PATH entry");

    let absolute_calls = AtomicUsize::new(0);
    let error = resolve_with_inputs(
        OsStr::new("probe-rs"),
        &executable,
        Some(&only_absolute),
        || {
            absolute_calls.fetch_add(1, Ordering::Relaxed);
            Ok(directory.path().to_path_buf())
        },
    )
    .expect_err("missing absolute PATH entry should not fall back to working directory");
    assert!(error
        .payload()
        .message
        .contains("neither the paired tools directory"));
    assert_eq!(absolute_calls.load(Ordering::Relaxed), 0);

    let candidate = directory.path().join("matched-relative").join(&filename);
    directory.file(&candidate);
    let mixed_paths = std::env::join_paths([
        absolute_missing.into_os_string(),
        OsString::from("missing-relative"),
        OsString::from("matched-relative"),
    ])
    .expect("join mixed PATH entries");

    let mixed_calls = AtomicUsize::new(0);
    let resolved = resolve_with_inputs(
        OsStr::new("probe-rs"),
        &executable,
        Some(&mixed_paths),
        || {
            mixed_calls.fetch_add(1, Ordering::Relaxed);
            Ok(directory.path().to_path_buf())
        },
    )
    .expect("second relative PATH entry should reuse the cached working directory");
    assert_eq!(resolved.path, candidate);
    assert_eq!(resolved.source, Source::Path);
    assert_eq!(mixed_calls.load(Ordering::Relaxed), 1);
}

#[cfg(windows)]
#[test]
fn drive_relative_path_entries_select_an_absolute_candidate_from_the_named_drive() {
    assert!(super::is_drive_relative(Path::new("C:")));
    assert!(super::is_drive_relative(Path::new(r"C:tools")));
    assert!(!super::is_drive_relative(Path::new(r"C:\tools")));
    assert!(!super::is_drive_relative(Path::new("tools")));

    let directory = TestDirectory::new();
    let (_installation, executable) = install(&directory);
    let tools = directory.path().join("path");
    let candidate = tools.join(crate::sys::executable_filename(OsStr::new("probe-rs")));
    directory.file(&candidate);
    let entry = drive_relative_spelling(&tools).expect("the test directory has a disk prefix");
    assert!(!Path::new(&entry).is_absolute());
    assert!(
        !directory.path().join(&entry).is_absolute(),
        "joining a drive-relative entry onto an absolute base leaves it non-absolute"
    );
    let paths = std::env::join_paths([OsStr::new(&entry)]).expect("join native PATH entry");

    let resolved = super::resolve_with_inputs(
        OsStr::new("probe-rs"),
        &executable,
        Some(&paths),
        || -> std::io::Result<PathBuf> {
            panic!("a drive-relative PATH entry must not consult the process working directory")
        },
    )
    .expect("the drive-relative entry names an eligible candidate");
    assert!(resolved.path.is_absolute());
    assert_eq!(
        fs::canonicalize(&resolved.path).expect("canonical selected candidate"),
        fs::canonicalize(&candidate).expect("canonical expected candidate")
    );
    assert_eq!(resolved.source, Source::Path);
}

#[cfg(unix)]
#[test]
fn unix_reads_a_drive_like_spelling_as_an_ordinary_name_not_a_drive() {
    // `C:tools` cannot even be one Unix PATH entry because `:` separates there, so
    // only the platform classifier is expressible; ordinary relative entries keep
    // their working-directory meaning through the shared PATH tests.
    assert!(!super::is_drive_relative(Path::new("C:tools")));
    assert!(!super::is_drive_relative(Path::new("C:")));
    assert!(!super::is_drive_relative(Path::new("")));
    assert!(!super::is_drive_relative(Path::new("/tools")));
    assert!(!super::is_drive_relative(Path::new("tools")));
}

/// A drive-relative spelling of `target`, relative to that drive's own current
/// directory. `..` components reach a target that is not below that directory
/// without writing anywhere outside the test directory.
#[cfg(windows)]
fn drive_relative_spelling(target: &Path) -> Option<String> {
    use std::path::{Component, Prefix};

    let drive = match target.components().next()? {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                format!("{}:", letter as char)
            }
            _ => return None,
        },
        _ => return None,
    };
    let mut base = std::path::absolute(Path::new(&drive)).ok()?;
    let mut parents = 0;
    loop {
        if let Some(remainder) = strip_prefix_ignore_case(target, &base) {
            let mut parts = vec!["..".to_owned(); parents];
            parts.extend(
                remainder
                    .components()
                    .map(|component| component.as_os_str().to_string_lossy().into_owned()),
            );
            return Some(format!("{drive}{}", parts.join("\\")));
        }
        parents += 1;
        if !base.pop() {
            return None;
        }
    }
}

#[cfg(windows)]
fn strip_prefix_ignore_case<'a>(path: &'a Path, base: &Path) -> Option<&'a Path> {
    let mut components = path.components();
    for base_component in base.components() {
        let component = components.next()?;
        if !component
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&base_component.as_os_str().to_string_lossy())
        {
            return None;
        }
    }
    Some(components.as_path())
}

#[test]
fn the_tool_directory_is_the_selected_candidates_parent() {
    #[cfg(unix)]
    let cases: &[(&str, Option<&str>)] = &[
        ("/opt/hand/tools/pkg/probe-rs", Some("/opt/hand/tools/pkg")),
        ("./custom/prog", Some("./custom")),
        ("custom/prog", Some("custom")),
        ("./custom/../prog", Some("./custom/..")),
        ("prog", None),
        (".", None),
        ("..", None),
        ("/", None),
    ];
    #[cfg(windows)]
    let cases: &[(&str, Option<&str>)] = &[
        (r"C:\Hand\tools\pkg\probe-rs", Some(r"C:\Hand\tools\pkg")),
        (r".\custom\prog", Some(r".\custom")),
        (r"custom\prog", Some(r"custom")),
        (r".\custom\..\prog", Some(r".\custom\..")),
        (r"C:probe-rs.exe", Some("C:")),
        (r"C:tools\probe-rs", Some(r"C:tools")),
        (
            r"\\?\C:\Hand\tools\pkg\probe-rs",
            Some(r"\\?\C:\Hand\tools\pkg"),
        ),
        ("prog", None),
        (".", None),
        (r"C:\", None),
    ];
    for (spelling, expected) in cases {
        let resolved = ResolvedExecutable {
            path: PathBuf::from(spelling),
            source: Source::Explicit,
        };
        assert_eq!(
            resolved.tool_directory().and_then(OsStr::to_str),
            *expected,
            "{spelling}"
        );
    }
}
