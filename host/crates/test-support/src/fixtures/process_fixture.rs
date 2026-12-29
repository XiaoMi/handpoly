use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

/// Run the selected std-only fixture mode, inheriting descendants' standard streams.
///
/// # Errors
/// Fails on invalid arguments, process/stream errors or an unreadable record path.
pub fn run() -> io::Result<()> {
    let mut native = env::args_os().skip(1);
    if native.next().as_deref() == Some(OsStr::new("download-resource")) {
        return run_download_resource(native.next());
    }

    let args: Vec<_> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("download-tool") => return run_download_tool(&env::current_exe()?, &args),
        Some("status-lock") => return run_status_lock(args.get(1)),
        Some("status-running") => return report_status(true),
        _ => {}
    }

    let mode = args.first().map(String::as_str).unwrap_or("identity");
    marker(mode)?;
    run_mode(mode, &args)?;
    io::stdout().flush()
}

fn run_mode(mode: &str, args: &[String]) -> io::Result<()> {
    match mode {
        "identity" => {
            println!(
                "FIXTURE_SOURCE_BEGIN\n{}\nFIXTURE_SOURCE_END",
                include_str!("process_fixture.rs")
            );
            Ok(())
        }
        "sleep" => {
            pause(args.get(1));
            Ok(())
        }
        "pipe-starter" => run_pipe_starter(args.get(1)),
        "lock-keeper" => run_lock_keeper(args.get(1)),
        "stop-unanswered" => run_stop_unanswered(args.get(1)),
        "stdin-eof" => {
            io::copy(&mut io::stdin().lock(), &mut io::sink())?;
            println!("FIXTURE_STDIN_EOF {}", std::process::id());
            Ok(())
        }
        "progress" => run_progress(),
        "sleep-release" => run_sleep_release(args.get(1), args.get(2)),
        "read-byte" => {
            let mut byte = [0];
            io::stdin().read_exact(&mut byte)?;
            println!("FIXTURE_BYTE {}", byte[0]);
            Ok(())
        }
        _ => Err(io::Error::other(format!("unknown fixture mode: {mode}"))),
    }
}

fn run_pipe_starter(arg: Option<&String>) -> io::Result<()> {
    let record = arg.ok_or_else(|| io::Error::other("release record path missing"))?;
    let child = spawn(&["sleep-release", "3000", record])?;
    println!("FIXTURE_CHILD {}", child.id());
    io::stdout().flush()?;
    thread::sleep(Duration::from_millis(150));
    println!("FIXTURE_STARTER_EXIT {}", std::process::id());
    io::stdout().flush()
}

fn run_sleep_release(arg: Option<&String>, record: Option<&String>) -> io::Result<()> {
    let record = Path::new(record.ok_or_else(|| io::Error::other("release record path missing"))?);
    pause(arg);
    fs::write(record, format!("FIXTURE_RELEASED {}\n", std::process::id()))
}

fn run_lock_keeper(arg: Option<&String>) -> io::Result<()> {
    let path = arg.ok_or_else(|| io::Error::other("lock path missing"))?;
    let path = std::path::Path::new(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    file.lock()?;
    println!("FIXTURE_LOCK_HELD {}", std::process::id());
    io::stdout().flush()?;
    io::copy(&mut io::stdin().lock(), &mut io::sink())?;
    file.unlock()?;
    Ok(())
}

fn run_stop_unanswered(arg: Option<&String>) -> io::Result<()> {
    let record = Path::new(arg.ok_or_else(|| io::Error::other("stop record path missing"))?);
    fs::write(
        record,
        format!("FIXTURE_STOP_ENTERED {}\n", std::process::id()),
    )?;
    println!("FIXTURE_STOP_ENTERED {}", std::process::id());
    io::stdout().flush()?;
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

fn run_status_lock(arg: Option<&String>) -> io::Result<()> {
    let path = Path::new(arg.ok_or_else(|| io::Error::other("lock path missing"))?);
    let held = match fs::OpenOptions::new().read(true).write(true).open(path) {
        Ok(file) => matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    report_status(held)
}

fn report_status(running: bool) -> io::Result<()> {
    let pid = match running {
        true => std::process::id().to_string(),
        false => "null".to_owned(),
    };
    println!("{{\"running\":{running},\"pid\":{pid}}}");
    io::stdout().flush()
}

fn run_progress() -> io::Result<()> {
    const CHUNK: usize = 64 * 1024;
    const ROUNDS: usize = 4;
    let bytes = vec![b'x'; CHUNK];
    let mut stderr = io::stderr().lock();
    for _ in 0..ROUNDS {
        io::stdout().write_all(&bytes)?;
        io::stdout().flush()?;
        stderr.write_all(&bytes)?;
        stderr.flush()?;
    }
    println!("FIXTURE_PROGRESS {}", CHUNK * ROUNDS);
    Ok(())
}

fn run_download_tool(executable: &Path, args: &[String]) -> io::Result<()> {
    let requested_exit = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--fixture-exit="))
        .map(str::parse::<u8>)
        .transpose()
        .map_err(|error| io::Error::other(format!("invalid fixture exit status: {error}")))?
        .unwrap_or(0);
    let working_directory = env::current_dir()?;
    let inherited_path = env::var_os("PATH").map(|path| path.to_string_lossy().into_owned());

    let mut record = String::from("{\"fixture\":\"download-tool\",\"executable\":");
    append_json_string(&mut record, &executable.display().to_string());
    record.push_str(",\"argv\":[");
    for (index, arg) in args.iter().enumerate() {
        if index != 0 {
            record.push(',');
        }
        append_json_string(&mut record, arg);
    }
    record.push_str("],\"path\":");
    append_optional_json_string(&mut record, inherited_path.as_deref());
    record.push_str(",\"working_directory\":");
    append_json_string(&mut record, &working_directory.display().to_string());
    record.push_str(&format!(",\"requested_exit\":{requested_exit}}}"));

    let mut stdout = io::stdout().lock();
    stdout.write_all(record.as_bytes())?;
    stdout.write_all(b"\n")?;
    stdout.flush()?;
    let mut stderr = io::stderr().lock();
    stderr.write_all(b"fixture stderr\n")?;
    stderr.flush()?;
    std::process::exit(i32::from(requested_exit));
}

fn run_download_resource(path: Option<OsString>) -> io::Result<()> {
    let path = path.ok_or_else(|| io::Error::other("download-resource needs one path argument"))?;
    let contents = fs::read(&path).map_err(|error| {
        io::Error::other(format!(
            "cannot read download resource {}: {error}",
            Path::new(&path).display()
        ))
    })?;
    let mut stdout = io::stdout().lock();
    stdout.write_all(&contents)?;
    stdout.flush()
}

fn append_optional_json_string(output: &mut String, value: Option<&str>) {
    if let Some(value) = value {
        append_json_string(output, value);
    } else {
        output.push_str("null");
    }
}

fn append_json_string(output: &mut String, value: &str) {
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character.is_control() => {
                output.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => output.push(character),
        }
    }
    output.push('"');
}

fn marker(mode: &str) -> io::Result<()> {
    println!("FIXTURE_ID {} {mode}", std::process::id());
    io::stdout().flush()
}

fn spawn(args: &[&str]) -> io::Result<std::process::Child> {
    Command::new(env::current_exe()?)
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
}

fn pause(arg: Option<&String>) {
    let millis = arg.and_then(|s| s.parse().ok()).unwrap_or(30000);
    thread::sleep(Duration::from_millis(millis));
}
