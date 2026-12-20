use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigureStartupMode {
    Administrator,
    Standard,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigureStartupArgs {
    pub mode: ConfigureStartupMode,
    pub user_sid: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StartupArgs {
    pub autostart: bool,
    pub add_to_launchpad: Option<PathBuf>,
    pub associated_file: Option<PathBuf>,
    pub self_test: bool,
}

/// Parses `--configure-startup <administrator|standard|disabled> <sid>` before single-instance routing.
/// Returns `None` when argv[1] is not `--configure-startup`, `Some(Err(1))` when invalid,
/// or `Some(Ok(...))` when well-formed.
pub fn parse_configure_startup<S: AsRef<str>>(
    args: &[S],
) -> Option<Result<ConfigureStartupArgs, i32>> {
    if args.first().map(AsRef::as_ref) != Some("--configure-startup") {
        return None;
    }
    if args.len() != 3 {
        return Some(Err(1));
    }
    let mode = match args[1].as_ref() {
        "administrator" => ConfigureStartupMode::Administrator,
        "standard" => ConfigureStartupMode::Standard,
        "disabled" => ConfigureStartupMode::Disabled,
        _ => return Some(Err(1)),
    };
    Some(Ok(ConfigureStartupArgs {
        mode,
        user_sid: args[2].as_ref().to_string(),
    }))
}

/// Checks whether a string is a Windows fully-qualified path (`C:\...`, `C:/...`, or UNC `\\...`),
/// rejecting relative, drive-relative (`C:foo`), and root-relative (`\foo`) paths.
pub fn is_fully_qualified_windows_path(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || s.chars().any(char::is_control) {
        return false;
    }
    let bytes = s.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    if s.starts_with("\\\\") && s.len() > 2 {
        return true;
    }
    false
}

/// Returns true if the path extension is one of LaunchPad's associated file formats.
pub fn is_associated_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    ext.eq_ignore_ascii_case("qdtbackup")
        || ext.eq_ignore_ascii_case("qdtplugin")
        || ext.eq_ignore_ascii_case("qdtstylebackup")
}

/// Parses command-line arguments (without executable argv[0]).
pub fn parse_args<S: AsRef<str>>(args: &[S]) -> StartupArgs {
    let mut out = StartupArgs::default();

    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_ref();
        if arg == "--autostart" {
            out.autostart = true;
            i += 1;
            continue;
        }
        if arg == "--self-test" {
            out.self_test = true;
            i += 1;
            continue;
        }
        if arg == "--add-to-launchpad" {
            if let Some(next) = args.get(i + 1).map(AsRef::as_ref)
                && is_fully_qualified_windows_path(next)
            {
                out.add_to_launchpad = Some(PathBuf::from(next));
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if out.associated_file.is_none() {
            let p = Path::new(arg);
            if is_associated_extension(p) {
                out.associated_file = Some(p.to_path_buf());
            }
        }
        i += 1;
    }

    out
}

pub fn parse_current_args() -> StartupArgs {
    let args: Vec<String> = std::env::args().skip(1).collect();
    parse_args(&args)
}
