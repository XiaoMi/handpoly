//! Dev-only fixtures: native process fixtures compiled directly from current
//! sources into Cargo's OUT_DIR, and binary fixtures generated at test runtime
//! into temporary directories.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;

#[doc(hidden)]
pub mod download_fake_programmer;
mod generated;
mod package;
#[doc(hidden)]
pub mod process_fixture;

pub use generated::{control_link_fixtures, plugin_pkg};
pub use package::package;

/// Return the freshly compiled fixture executable.
///
/// # Errors
/// Returns [`io::ErrorKind::Unsupported`] for a cross-target build. Such a build
/// is compilation evidence only and must never execute a host or stale fixture.
pub fn process_fixture() -> io::Result<&'static Path> {
    resolve(
        env!("HAND_PROCESS_FIXTURE_NATIVE") == "1",
        env!("HAND_PROCESS_FIXTURE"),
    )
}

/// Return the freshly compiled download fake programmer.
///
/// # Errors
/// Returns [`io::ErrorKind::Unsupported`] for a cross-target build. Such a build
/// is compilation evidence only and must never execute a host or stale fixture.
pub fn download_fake_programmer() -> io::Result<&'static Path> {
    resolve(
        env!("HAND_DOWNLOAD_FAKE_PROGRAMMER_NATIVE") == "1",
        env!("HAND_DOWNLOAD_FAKE_PROGRAMMER"),
    )
}

fn resolve(native: bool, path: &'static str) -> io::Result<&'static Path> {
    if !native || path.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "non-native process fixture is not executable",
        ));
    }
    Ok(Path::new(path))
}

/// Read the lossless argv record the fake programmer wrote at `path`.
///
/// # Errors
/// Fails when the file cannot be read, carries another host's tag or is not a
/// complete version-1 record.
pub fn read_argv_record(path: &Path) -> io::Result<Vec<OsString>> {
    parse_argv_record(&fs::read(path)?)
}

fn parse_argv_record(bytes: &[u8]) -> io::Result<Vec<OsString>> {
    let body = bytes
        .strip_prefix(download_fake_programmer::ARGV_RECORD_MAGIC)
        .ok_or_else(|| io::Error::other("not a fake-programmer argv record"))?;
    let (&tag, mut rest) = body
        .split_first()
        .ok_or_else(|| io::Error::other("not a fake-programmer argv record"))?;
    if tag != download_fake_programmer::HOST_TAG {
        return Err(io::Error::other(
            "argv record host tag does not match this host",
        ));
    }
    let mut count = take_u32(&mut rest)?;
    let mut args = Vec::new();
    while count > 0 {
        let unit_count = take_u32(&mut rest)? as usize;
        let units_len = unit_bytes(unit_count)?;
        if rest.len() < units_len {
            return Err(io::Error::other("truncated argv record argument"));
        }
        let (units, tail) = rest.split_at(units_len);
        args.push(units_to_arg(units)?);
        rest = tail;
        count -= 1;
    }
    if !rest.is_empty() {
        return Err(io::Error::other("trailing bytes after the argv record"));
    }
    Ok(args)
}

fn take_u32(bytes: &mut &[u8]) -> io::Result<u32> {
    let (chunk, rest) = bytes
        .split_at_checked(4)
        .ok_or_else(|| io::Error::other("truncated argv record header"))?;
    *bytes = rest;
    Ok(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
}

#[cfg(unix)]
fn unit_bytes(unit_count: usize) -> io::Result<usize> {
    Ok(unit_count)
}

#[cfg(windows)]
fn unit_bytes(unit_count: usize) -> io::Result<usize> {
    unit_count
        .checked_mul(2)
        .ok_or_else(|| io::Error::other("argv record unit count exceeds the addressable length"))
}

#[cfg(unix)]
fn units_to_arg(units: &[u8]) -> io::Result<OsString> {
    use std::os::unix::ffi::OsStringExt as _;

    Ok(OsString::from_vec(units.to_vec()))
}

#[cfg(windows)]
fn units_to_arg(units: &[u8]) -> io::Result<OsString> {
    use std::os::windows::ffi::OsStringExt as _;

    let wide: Vec<u16> = units
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    Ok(OsString::from_wide(&wide))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::{Read as _, Write as _};
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    #[test]
    fn non_native_fixture_execution_is_rejected() {
        assert_eq!(
            resolve(false, "stale-fixture.exe").unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert_eq!(
            resolve(true, "").unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }

    #[test]
    fn native_fixture_spawn_and_source_freshness() {
        let path = process_fixture().expect("this test requires HOST=TARGET");
        assert!(path.is_file());
        assert_eq!(path.parent().unwrap().file_name().unwrap(), "out");
        let output = std::env::temp_dir().join(format!(
            "hand-fixture-{}-{}.txt",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut child = Command::new(path)
            .arg("identity")
            .stdin(Stdio::null())
            .stdout(File::create(&output).unwrap())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let execution_deadline = deadline - Duration::from_millis(500);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= execution_deadline {
                child.kill().unwrap();
                while child.try_wait().unwrap().is_none() {
                    assert!(
                        Instant::now() < deadline,
                        "killed identity fixture was not reaped within the original budget"
                    );
                    thread::sleep(Duration::from_millis(5));
                }
                panic!("native identity fixture timed out; killed and reaped within its original budget");
            }
            thread::sleep(Duration::from_millis(5));
        };
        assert!(status.success());
        let text = fs::read_to_string(&output).unwrap();
        fs::remove_file(output).unwrap();
        assert!(text.contains(&format!("FIXTURE_ID {} identity", child.id())));
        let source = text
            .split_once("FIXTURE_SOURCE_BEGIN\n")
            .unwrap()
            .1
            .split_once("\nFIXTURE_SOURCE_END")
            .unwrap()
            .0;
        // println on Windows can render CRLF; compare the actual current source bytes
        // after only newline normalization, not a timestamp or an arbitrary marker.
        assert_eq!(
            source.replace("\r\n", "\n"),
            include_str!("process_fixture.rs").replace("\r\n", "\n")
        );
        println!(
            "native fixture spawn pid={} source freshness verified path={}",
            child.id(),
            path.display()
        );
    }

    #[test]
    fn native_download_tool_mode_records_argv_and_inherited_context() {
        let fixture = process_fixture().expect("this test requires HOST=TARGET");
        let scratch = std::env::temp_dir().join(format!(
            "hand-fixture-download-tool-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&scratch).expect("exclusively create fixture scratch directory");
        let working_directory = scratch.join("work");
        fs::create_dir(&working_directory).expect("create fixture working directory");
        let normalize_path = |path: &Path| {
            let path = path.display().to_string();
            #[cfg(windows)]
            {
                if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
                    return format!(r"\\{unc}");
                }
                path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
            }
            #[cfg(not(windows))]
            path
        };
        let expected_executable =
            normalize_path(&fs::canonicalize(fixture).expect("canonical fixture executable"));
        // The fixture reports `env::current_dir()`, which Windows answers without
        // the verbatim prefix a canonical scratch path carries, so the expectation
        // keeps the absolute spelling the child actually reports.
        let expected_working_directory = normalize_path(&working_directory);
        let path = "fixture-path-sentinel";
        let mut child = Command::new(fixture)
            .args([
                "download-tool",
                "spaced argument",
                "naïve",
                "--fixture-exit=9",
            ])
            .env("PATH", path)
            .current_dir(&working_directory)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn native download-tool fixture");
        let mut stdout = child.stdout.take().expect("captured fixture stdout");
        let mut stderr = child.stderr.take().expect("captured fixture stderr");
        let stdout_reader = thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout.read_to_end(&mut bytes).expect("read fixture stdout");
            bytes
        });
        let stderr_reader = thread::spawn(move || {
            let mut bytes = Vec::new();
            stderr.read_to_end(&mut bytes).expect("read fixture stderr");
            bytes
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        let execution_deadline = deadline - Duration::from_millis(500);
        let status = loop {
            if let Some(status) = child.try_wait().expect("poll native download-tool fixture") {
                break status;
            }
            if Instant::now() >= execution_deadline {
                child
                    .kill()
                    .expect("kill timed-out native download-tool fixture");
                while child.try_wait().expect("poll killed fixture").is_none() {
                    assert!(
                        Instant::now() < deadline,
                        "killed download-tool fixture was not reaped within the original budget"
                    );
                    thread::sleep(Duration::from_millis(5));
                }
                fs::remove_dir_all(&scratch).expect("remove timed-out fixture scratch directory");
                panic!("native download-tool fixture timed out; killed and reaped within its original budget");
            }
            thread::sleep(Duration::from_millis(5));
        };
        let stdout = stdout_reader.join().expect("join fixture stdout reader");
        let stderr = stderr_reader.join().expect("join fixture stderr reader");
        fs::remove_dir_all(&scratch).expect("remove fixture test scratch directory");

        assert_eq!(status.code(), Some(9));
        assert_eq!(stderr.as_slice(), b"fixture stderr\n");
        let record = String::from_utf8(stdout).expect("fixture observation is UTF-8");
        let json_path = |path: &str| path.replace('\\', "\\\\").replace('"', "\\\"");
        assert!(record.contains("\"fixture\":\"download-tool\""), "{record}");
        assert!(
            record.contains(&format!(
                "\"executable\":\"{}\"",
                json_path(&expected_executable)
            )),
            "{record}"
        );
        assert!(
            record.contains(
                "\"argv\":[\"download-tool\",\"spaced argument\",\"naïve\",\"--fixture-exit=9\"]"
            ),
            "{record}"
        );
        assert!(record.contains(&format!("\"path\":\"{path}\"")), "{record}");
        assert!(
            record.contains(&format!(
                "\"working_directory\":\"{}\"",
                json_path(&expected_working_directory)
            )),
            "{record}"
        );
        assert!(record.contains("\"requested_exit\":9}"), "{record}");
    }

    fn argv_record_arguments(names: &[&str]) -> Vec<std::ffi::OsString> {
        names.iter().map(std::ffi::OsString::from).collect()
    }

    #[test]
    fn argv_record_round_trips_boundary_arguments() {
        let recorded = argv_record_arguments(&[
            "",
            "with space",
            "中文",
            "quote\"back\\slash",
            "meta;|&$`",
            "braced {port}",
        ]);
        let bytes =
            download_fake_programmer::encode_argv_record(&recorded).expect("an encodable record");
        assert_eq!(
            parse_argv_record(&bytes).expect("a decodable record"),
            recorded
        );
    }

    #[test]
    fn argv_record_rejects_truncation_trailing_bytes_and_foreign_tags() {
        let bytes = download_fake_programmer::encode_argv_record(&argv_record_arguments(&["one"]))
            .expect("an encodable record");
        assert!(parse_argv_record(&bytes[..bytes.len() - 1]).is_err());
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(parse_argv_record(&trailing).is_err());
        let mut foreign = bytes;
        foreign[download_fake_programmer::ARGV_RECORD_MAGIC.len()] =
            if download_fake_programmer::HOST_TAG == b'U' {
                b'W'
            } else {
                b'U'
            };
        assert!(parse_argv_record(&foreign).is_err());
    }

    fn scratch_directory(name: &str) -> std::path::PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "hand-download-fixture-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).expect("create fixture scratch directory");
        directory
    }

    fn wait_bounded(child: &mut std::process::Child, label: &str) -> std::process::ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(5);
        let execution_deadline = deadline - Duration::from_millis(500);
        loop {
            if let Some(status) = child.try_wait().expect("poll fixture child") {
                return status;
            }
            if Instant::now() >= execution_deadline {
                child.kill().expect("kill timed-out fixture child");
                while child
                    .try_wait()
                    .expect("poll killed fixture child")
                    .is_none()
                {
                    assert!(
                        Instant::now() < deadline,
                        "killed {label} fixture was not reaped within the original budget"
                    );
                    thread::sleep(Duration::from_millis(5));
                }
                panic!("{label} fixture timed out; killed and reaped within its original budget");
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn fixture_eof_accepts_null_and_refuses_input_byte() {
        let fixture = download_fake_programmer().expect("this test requires HOST=TARGET");
        let mut null_stdin = Command::new(fixture)
            .env("HAND_FAKE_REQUIRE_STDIN_EOF", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn EOF fixture with null stdin");
        assert!(wait_bounded(&mut null_stdin, "null-stdin EOF").success());

        let mut fed = Command::new(fixture)
            .env("HAND_FAKE_REQUIRE_STDIN_EOF", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn EOF fixture with a live pipe");
        let mut stdin = fed.stdin.take().expect("fixture stdin pipe");
        stdin.write_all(b"x").expect("write one input byte");
        drop(stdin);
        let status = wait_bounded(&mut fed, "one-byte stdin");
        assert_eq!(
            status.code(),
            Some(1),
            "one input byte is an ordinary fixture failure"
        );
    }

    #[test]
    fn fixture_reports_records_and_exits_with_the_configured_code() {
        let fixture = download_fake_programmer().expect("this test requires HOST=TARGET");
        let scratch = scratch_directory("report");
        let record = scratch.join("argv.bin");
        let marker = scratch.join("ran");
        let captured = scratch.join("stdout");
        let mut child = Command::new(fixture)
            .args(["COM19", "115200", "image.bin"])
            .env("HAND_FAKE_ARGV_RECORD", &record)
            .env("HAND_FAKE_RUN_MARKER", &marker)
            .env("HAND_FAKE_REPORT", "port-baud-image")
            .env("HAND_FAKE_EXIT_CODE", "7")
            .stdin(Stdio::null())
            .stdout(File::create(&captured).expect("fixture stdout capture"))
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn reporting fixture");
        let status = wait_bounded(&mut child, "reporting");
        assert_eq!(status.code(), Some(7));
        assert_eq!(
            fs::read_to_string(&marker).expect("the run marker"),
            "ran\n"
        );
        assert_eq!(
            fs::read(&captured).expect("the captured report"),
            b"port=COM19 baud=115200 image=image.bin\n"
        );
        assert_eq!(
            read_argv_record(&record).expect("the argv record"),
            ["COM19", "115200", "image.bin"]
                .iter()
                .map(std::ffi::OsString::from)
                .collect::<Vec<_>>()
        );
        fs::remove_dir_all(&scratch).expect("remove fixture scratch directory");
    }

    #[cfg(unix)]
    #[test]
    fn fixture_self_signal_aborts_after_flushing_non_newline_tails() {
        use std::os::unix::process::ExitStatusExt as _;

        let fixture = download_fake_programmer().expect("this test requires HOST=TARGET");
        let scratch = scratch_directory("abort");
        let stdout_tail = scratch.join("stdout-tail");
        let stderr_tail = scratch.join("stderr-tail");
        fs::write(&stdout_tail, b"stdout tail without newline").expect("write the stdout tail");
        fs::write(&stderr_tail, b"stderr tail without newline").expect("write the stderr tail");
        let captured_stdout = scratch.join("stdout");
        let captured_stderr = scratch.join("stderr");
        let mut child = Command::new(fixture)
            .env("HAND_FAKE_STDOUT_FILE", &stdout_tail)
            .env("HAND_FAKE_STDERR_FILE", &stderr_tail)
            .env("HAND_FAKE_SELF_SIGNAL", "abort")
            .stdin(Stdio::null())
            .stdout(File::create(&captured_stdout).expect("fixture stdout capture"))
            .stderr(File::create(&captured_stderr).expect("fixture stderr capture"))
            .spawn()
            .expect("spawn self-signalling fixture");
        let status = wait_bounded(&mut child, "self-signal");
        assert_eq!(
            status.signal(),
            Some(nix::sys::signal::Signal::SIGABRT as i32),
            "std::process::abort terminates with SIGABRT"
        );
        assert_eq!(
            fs::read(&captured_stdout).expect("the captured stdout tail"),
            b"stdout tail without newline"
        );
        assert_eq!(
            fs::read(&captured_stderr).expect("the captured stderr tail"),
            b"stderr tail without newline"
        );
        fs::remove_dir_all(&scratch).expect("remove fixture scratch directory");
    }
}
