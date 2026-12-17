use std::{
    env,
    ffi::OsStr,
    path::Path,
    process::{Command, ExitCode},
};

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let task = args.next();
    if args.next().is_some() {
        eprintln!("usage: cargo xtask check|ext-id");
        return ExitCode::FAILURE;
    }

    let result = match task.as_deref() {
        Some(task) if task == OsStr::new("check") => check(),
        Some(task) if task == OsStr::new("ext-id") => extension_id(),
        _ => Err("usage: cargo xtask check|ext-id".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn extension_id() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("expected xtask under the workspace root")?;
    let script = r#"
        import { readFileSync } from 'node:fs';
        import { createHash } from 'node:crypto';
        const { key } = JSON.parse(readFileSync('extension/manifest.json', 'utf8'));
        const id = createHash('sha256').update(Buffer.from(key, 'base64')).digest('hex')
            .slice(0, 32).replace(/[0-9a-f]/g, digit => String.fromCharCode(97 + parseInt(digit, 16)));
        console.log(id);
    "#;
    let status = Command::new("node")
        .args(["--input-type=module", "-e", script])
        .current_dir(root)
        .status()
        .map_err(|error| format!("Could not start Node for ext-id: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Could not derive the extension ID ({status})"))
    }
}

fn check() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("expected xtask under the workspace root")?;
    let cargo = env!("CARGO");

    run(root, cargo, &["fmt", "--all", "--", "--check"])?;
    run(
        root,
        cargo,
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run(root, cargo, &["test", "--workspace", "--locked"])?;

    #[cfg(windows)]
    run(
        root,
        "powershell.exe",
        &[
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "RemoteSigned",
            "-File",
            "scripts/check-file-size.ps1",
        ],
    )?;
    #[cfg(not(windows))]
    run(root, "sh", &["scripts/check-file-size.sh"])?;

    run(root, cargo, &["deny", "--locked", "check"])
}

fn run(root: &Path, program: &str, args: &[&str]) -> Result<(), String> {
    let description = format!("{program} {}", args.join(" "));
    eprintln!("> {description}");
    let status = Command::new(program)
        .args(args)
        .current_dir(root)
        .status()
        .map_err(|error| format!("could not run {description}: {error}"))?;
    if !status.success() {
        return Err(format!("{description} failed ({status})"));
    }
    Ok(())
}
