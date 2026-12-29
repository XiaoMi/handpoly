//! The file-path grammar.
//!
//! `openspec/specs/control-link/spec.md` ("File paths") defines a path, and this
//! module is the host's one implementation of that rule; the message builders
//! and the client cite it rather than restate it. A path names a file and never
//! a directory, so a trailing slash is a violation: `/product/` is a byte prefix
//! a listing filters by, not an object.
//!
//! Identity is byte for byte: no case folding and no Unicode normalisation, so
//! `/Product/A.py` and `/product/a.py` are two files. The length bound counts
//! bytes, not characters, because it exists to bound the frame that carries the
//! path.

/// Longest path the grammar allows, in bytes.
pub const MAX_PATH_BYTES: usize = 128;

/// A candidate path that violates the grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidPath {
    /// The path does not begin with `/`.
    Relative,
    /// The path ends with `/`.
    TrailingSlash,
    /// A segment between two slashes is empty.
    EmptySegment,
    /// A segment is `.` or `..`.
    DotSegment,
    /// The path contains a NUL character.
    Nul,
    /// The path is longer than [`MAX_PATH_BYTES`] bytes.
    TooLong,
}

impl InvalidPath {
    /// The rule the candidate broke, for a caller that reports its own context.
    pub fn message(self) -> String {
        match self {
            InvalidPath::Relative => "path must begin with `/`".to_string(),
            InvalidPath::TrailingSlash => "path must not end with `/`".to_string(),
            InvalidPath::EmptySegment => {
                "every segment between slashes must be non-empty".to_string()
            }
            InvalidPath::DotSegment => "no segment may be `.` or `..`".to_string(),
            InvalidPath::Nul => "path must not contain a NUL character".to_string(),
            InvalidPath::TooLong => format!("path must be at most {MAX_PATH_BYTES} bytes"),
        }
    }
}

impl std::fmt::Display for InvalidPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for InvalidPath {}

/// Check `path` against the grammar.
///
/// A [`String`] is already UTF-8, so only the structural rules and the byte bound
/// remain to be checked here.
pub fn validate(path: &str) -> Result<(), InvalidPath> {
    if path.len() > MAX_PATH_BYTES {
        return Err(InvalidPath::TooLong);
    }
    if path.contains('\0') {
        return Err(InvalidPath::Nul);
    }
    let Some(rest) = path.strip_prefix('/') else {
        return Err(InvalidPath::Relative);
    };
    if rest.ends_with('/') {
        return Err(InvalidPath::TrailingSlash);
    }

    for segment in rest.split('/') {
        if segment.is_empty() {
            return Err(InvalidPath::EmptySegment);
        }
        if segment == "." || segment == ".." {
            return Err(InvalidPath::DotSegment);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{validate, InvalidPath, MAX_PATH_BYTES};

    /// One row per rule the grammar states: an accepted spelling names one file,
    /// and a refused one names the rule it broke, before any I/O is attempted.
    #[test]
    fn the_grammar_accepts_and_refuses_by_rule() {
        for (case, path, expected) in [
            ("a well-formed path", "/product/actions.py", Ok(())),
            ("a dotted suffix", "/product/actions.py.deploy", Ok(())),
            ("one segment", "/a", Ok(())),
            ("upper case identity", "/Product/A.py", Ok(())),
            ("lower case identity", "/product/a.py", Ok(())),
            ("a near spelling", "/produkt/alias", Ok(())),
            (
                "a relative path",
                "product/actions.py",
                Err(InvalidPath::Relative),
            ),
            ("an empty path", "", Err(InvalidPath::Relative)),
            (
                "a parent segment",
                "/product/../board/alias",
                Err(InvalidPath::DotSegment),
            ),
            (
                "a current segment",
                "/./alias",
                Err(InvalidPath::DotSegment),
            ),
            ("a lone parent segment", "/..", Err(InvalidPath::DotSegment)),
            (
                "an empty segment",
                "/product//alias",
                Err(InvalidPath::EmptySegment),
            ),
            ("the root alone", "/", Err(InvalidPath::EmptySegment)),
            (
                "a trailing slash",
                "/product/",
                Err(InvalidPath::TrailingSlash),
            ),
            ("a NUL character", "/product/al\0ias", Err(InvalidPath::Nul)),
        ] {
            assert_eq!(validate(path), expected, "case {case}: validate {path:?}");
        }

        // Identity is byte for byte: these are two files, not one, because
        // matching applies no case folding or Unicode normalisation.
        assert_ne!(
            "/Product/A.py".as_bytes(),
            "/product/a.py".as_bytes(),
            "case upper and lower case: the two spellings are distinct bytes"
        );
    }

    #[test]
    fn the_bound_counts_bytes_and_is_inclusive() {
        let at_limit = format!("/{}", "a".repeat(MAX_PATH_BYTES - 1));
        assert_eq!(at_limit.len(), 128);
        assert_eq!(validate(&at_limit), Ok(()));

        let over = format!("/{}", "a".repeat(MAX_PATH_BYTES));
        assert_eq!(over.len(), 129);
        assert_eq!(validate(&over), Err(InvalidPath::TooLong));

        // 63 two-byte characters are 126 bytes after the slash; 64 are 129, so
        // a character-counting bound would wrongly accept the longer one.
        let narrow = format!("/{}", "é".repeat(63));
        assert_eq!(validate(&narrow), Ok(()));
        let wide = format!("/{}", "é".repeat(64));
        assert_eq!(wide.chars().count(), 65);
        assert_eq!(validate(&wide), Err(InvalidPath::TooLong));
    }
}
