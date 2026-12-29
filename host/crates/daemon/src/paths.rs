//! Paths as people read them.

use std::path::Path;

/// Renders `path` for a diagnostic, a warning or a line of human-readable output.
///
/// On Windows `fs::canonicalize` answers a verbatim path, `\\?\C:\...` (or
/// `\\?\UNC\server\share\...`). A stored value keeps that spelling on purpose: it
/// is what buys long-path support, and a recorded binding must name the very file
/// it was built from. A person reading a message is not a path parser, so the
/// prefix is dropped where the path is only printed. Everything else, including
/// every path on Unix, renders unchanged.
pub fn readable(path: impl AsRef<Path>) -> String {
    crate::sys::render_readable_path(&path.as_ref().display().to_string())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::readable;

    /// A path the host spells without a verbatim prefix renders unchanged, which is
    /// what every message about a scratch file and every Unix suite relies on.
    #[test]
    fn an_ordinary_path_renders_unchanged() {
        let path = Path::new("scratch").join("hand").join("daemon.log");
        assert_eq!(readable(&path), path.display().to_string());
    }

    /// `canonicalize` answers the verbatim form; a message drops the prefix while
    /// the stored value keeps it.
    #[cfg(windows)]
    #[test]
    fn a_verbatim_path_loses_the_prefix() {
        for (case, path, rendered) in [
            (
                "drive path",
                r"\\?\C:\state\hand\plugin.json",
                r"C:\state\hand\plugin.json",
            ),
            ("drive root", r"\\?\C:\", r"C:\"),
            ("plain drive path", r"C:\state", r"C:\state"),
            (
                "unc path",
                r"\\?\UNC\server\share\plugin.json",
                r"\\server\share\plugin.json",
            ),
            (
                "plain unc path",
                r"\\server\share\plugin.json",
                r"\\server\share\plugin.json",
            ),
        ] {
            assert_eq!(
                readable(Path::new(path)),
                rendered,
                "{case}: {path} renders as {rendered}"
            );
        }
    }

    /// A Unix name may begin with the same bytes, so nothing is stripped there.
    #[cfg(not(windows))]
    #[test]
    fn a_unix_name_that_looks_verbatim_renders_unchanged() {
        assert_eq!(readable(Path::new(r"\\?\tmp\app.bin")), r"\\?\tmp\app.bin");
    }
}
