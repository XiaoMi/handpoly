//! Binary fixtures generated at test runtime into temporary directories.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

static CONTROL_LINK: OnceLock<PathBuf> = OnceLock::new();
static PLUGIN_PKG: OnceLock<PathBuf> = OnceLock::new();

const PYTHON_CANDIDATES: [(&str, &[&str]); 3] =
    [("python3", &[]), ("python", &[]), ("py", &["-3"])];

const CONTROL_LINK_GENERATOR: &str = "scripts/generate-control-link-fixtures.py";
const PLUGIN_PACKAGE_GENERATOR: &str = "scripts/generate-plugin-package-fixtures.py";

/// The generated control-link vector directory.
///
/// The first call in a test process runs the fixture generator once into a
/// fresh temporary directory outside the worktree; later calls in the same
/// process return that directory.
///
/// # Panics
/// Fails the test when no Python 3 interpreter can run the generator or the
/// generator exits non-zero, naming the interpreter or quoting its stderr.
pub fn control_link_fixtures() -> &'static Path {
    CONTROL_LINK.get_or_init(|| generate(CONTROL_LINK_GENERATOR, "control-link-fixtures"))
}

/// The generated canonical `plugin.pkg`.
///
/// The first call in a test process runs the fixture generator once into a
/// fresh temporary directory outside the worktree; later calls in the same
/// process return that file.
///
/// # Panics
/// Fails the test when no Python 3 interpreter can run the generator or the
/// generator exits non-zero, naming the interpreter or quoting its stderr.
pub fn plugin_pkg() -> &'static Path {
    PLUGIN_PKG.get_or_init(|| {
        generate(PLUGIN_PACKAGE_GENERATOR, "plugin-package-fixtures").join("plugin.pkg")
    })
}

fn generate(generator: &str, fixtures: &str) -> PathBuf {
    let generator = repo_root().join(generator);
    let output = crate::scratch::root("hand-generated", fixtures, |_| true);
    run_generator(&generator, &output);
    output
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../")
}

fn run_generator(generator: &Path, output: &Path) {
    let mut missing: Vec<&str> = Vec::new();
    for (program, before) in PYTHON_CANDIDATES {
        let mut command = Command::new(program);
        command
            .args(before)
            .arg(generator)
            .arg("--write")
            .arg(output);
        match command.output() {
            Ok(run) if run.status.success() => return,
            Ok(run) => panic!(
                "fixture generation failed: `{program}` running {} reported:\n{}",
                generator.display(),
                String::from_utf8_lossy(&run.stderr).trim()
            ),
            Err(error) if error.kind() == io::ErrorKind::NotFound => missing.push(program),
            Err(error) => {
                panic!("fixture generation failed: `{program}` cannot be started: {error}")
            }
        }
    }
    panic!(
        "fixture generation needs a Python 3 interpreter, but none of python3, python, py -3 could be started ({}); install Python 3 to run the fixture-consuming tests",
        missing.join(", ")
    );
}

#[cfg(test)]
mod tests {
    use super::{control_link_fixtures, plugin_pkg};

    #[test]
    fn control_link_fixtures_generate_into_a_temporary_directory() {
        let directory = control_link_fixtures();
        let vectors: Vec<_> = std::fs::read_dir(directory)
            .expect("the generated directory exists")
            .map(|entry| entry.expect("a readable entry").path())
            .filter(|path| path.extension().is_some_and(|name| name == "bin"))
            .collect();
        assert_eq!(vectors.len(), 20, "every vector is generated");
        let ping = std::fs::read(directory.join("ping.req.bin")).expect("the ping vector");
        assert_eq!(
            ping.first(),
            Some(&0x00),
            "a frame opens with the delimiter"
        );
    }

    #[test]
    fn generated_fixtures_are_reused_within_the_process() {
        let package = plugin_pkg();
        assert!(std::ptr::eq(package, plugin_pkg()), "one generated path");
        let bytes = std::fs::read(package).expect("the generated package");
        assert_eq!(&bytes[..4], b"HPKG", "the package header is generated");
        assert!(control_link_fixtures().join("pong.res.bin").is_file());
    }
}
