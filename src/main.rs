//! Launch one local activity. File and Git access require independent explicit paths.
const USAGE: &str =
    "synweft [--project TRUSTED_FOLDER] [--file TRUSTED_TEXT] [--repo TRUSTED_WORKTREE]";

fn main() -> std::process::ExitCode {
    let mut args = std::env::args_os().skip(1);
    let mut project = None;
    let (mut root, mut file) = (None, None);
    while let Some(flag) = args.next() {
        if flag == "--help" {
            println!(
                "{USAGE}\nOpen a sample or a UTF-8 draft up to 64 KiB. Ctrl+S saves a new copy. Git status is read once. Notes stay in memory."
            );
            return std::process::ExitCode::SUCCESS;
        }
        match (flag.to_str(), args.next()) {
            (Some("--project"), Some(path)) if project.is_none() => {
                project = Some(std::path::PathBuf::from(path))
            }
            (Some("--file"), Some(path)) if file.is_none() => {
                file = Some(std::path::PathBuf::from(path))
            }
            (Some("--repo"), Some(path)) if root.is_none() => {
                root = Some(std::path::PathBuf::from(path))
            }
            _ => {
                eprintln!("Usage: {USAGE}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }
    let result = synweft::run_space(project.as_deref(), file.as_deref(), root.as_deref());
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("synweft: {reason}");
            std::process::ExitCode::FAILURE
        }
    }
}
