use std::process::{Command, Output, Stdio};

fn piped(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_newstail"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn reading_requires_a_terminal() {
    let output = piped(&[]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("terminal"));
    assert!(output.stdout.is_empty());
}

#[test]
fn help_and_version_work_without_a_terminal() {
    for flag in ["-h", "--help"] {
        let output = piped(&[flag]);
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("Usage: newstail"));
    }
    let output = piped(&["--version"]);
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        concat!("newstail ", env!("CARGO_PKG_VERSION"), "\n").as_bytes()
    );
}

#[test]
fn unsupported_output_modes_are_usage_errors() {
    for flag in ["--json", "--batch", "--stream"] {
        assert_eq!(piped(&[flag]).status.code(), Some(2));
    }
}
