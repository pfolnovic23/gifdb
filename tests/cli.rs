use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::tempdir;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_gifdb")
}

fn run_ok(args: &[&str]) -> String {
    let output = Command::new(bin()).args(args).output().unwrap();
    assert!(
        output.status.success(),
        "command failed: {:?}\nstdout:\n{}\nstderr:\n{}",
        args,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn run_err(args: &[&str]) -> Output {
    let output = Command::new(bin()).args(args).output().unwrap();
    assert!(
        !output.status.success(),
        "command unexpectedly succeeded: {:?}\nstdout:\n{}\nstderr:\n{}",
        args,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

#[test]
fn test_cli_end_to_end_covers_all_commands() {
    let directory = tempdir().unwrap();
    let db_path = directory.path().join("cli.gif");
    let db_path_string = db_path.to_string_lossy().to_string();

    let create = run_ok(&["create", &db_path_string]);
    assert!(create.contains("created"));

    let inspect_empty = run_ok(&["inspect", &db_path_string]);
    assert!(inspect_empty.contains("Tables:\n(none)"));
    let list_empty = run_ok(&["table", "list", &db_path_string]);
    assert_eq!(list_empty.trim(), "");

    let table_create = run_ok(&[
        "table",
        "create",
        &db_path_string,
        "users",
        "id:u32",
        "name:str",
        "email:str",
    ]);
    assert!(table_create.contains("created table users"));

    let list = run_ok(&["table", "list", &db_path_string]);
    assert_eq!(list.trim(), "users");

    let empty_scan = run_ok(&["scan", &db_path_string, "users"]);
    assert_eq!(empty_scan.trim(), "");
    run_err(&["scan", &db_path_string, "missing"]);

    run_ok(&[
        "insert",
        &db_path_string,
        "users",
        r#"{"id":1,"name":"Pavel","email":"p@gifdb.dev"}"#,
    ]);
    run_ok(&[
        "insert",
        &db_path_string,
        "users",
        r#"{"id":2,"name":"Ana","email":"a@gifdb.dev"}"#,
    ]);

    let scan = run_ok(&["scan", &db_path_string, "users"]);
    assert!(scan.contains(r#""id":1"#));
    assert!(scan.contains(r#""id":2"#));

    let get = run_ok(&["get", &db_path_string, "users", "--where", "id=1"]);
    assert!(get.contains(r#""name":"Pavel""#));
    let empty_get = run_ok(&["get", &db_path_string, "users", "--where", "id=999"]);
    assert_eq!(empty_get.trim(), "");
    run_err(&["get", &db_path_string, "missing", "--where", "id=1"]);

    let inspect_full = run_ok(&["inspect", &db_path_string]);
    assert!(inspect_full.contains("SCHEMA"));
    assert!(inspect_full.contains("DATA/R"));

    let verify = run_ok(&["verify", &db_path_string]);
    assert!(verify.contains("verified"));

    let delete = run_ok(&["delete", &db_path_string, "users", "--where", "id=2"]);
    assert!(delete.contains("deleted 1 row(s)"));
    let no_delete = run_ok(&["delete", &db_path_string, "users", "--where", "id=999"]);
    assert!(no_delete.contains("deleted 0 row(s)"));
    run_err(&["delete", &db_path_string, "missing", "--where", "id=1"]);

    let scan_after_delete = run_ok(&["scan", &db_path_string, "users"]);
    assert!(scan_after_delete.contains(r#""id":1"#));
    assert!(!scan_after_delete.contains(r#""id":2"#));

    run_ok(&[
        "table",
        "create",
        &db_path_string,
        "posts",
        "id:u32",
        "body:str",
    ]);
    let dropped = run_ok(&["table", "drop", &db_path_string, "posts"]);
    assert!(dropped.contains("dropped table posts"));
}

#[test]
fn test_cli_rejects_non_gifdb_fixture() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("heart-smoking-heart.gif");
    let fixture_string = fixture.to_string_lossy().to_string();

    let inspect = run_err(&["inspect", &fixture_string]);
    let stderr = String::from_utf8(inspect.stderr).unwrap();
    assert!(stderr.contains("gif does not contain a gifdb payload"));

    let verify = run_err(&["verify", &fixture_string]);
    let stderr = String::from_utf8(verify.stderr).unwrap();
    assert!(stderr.contains("gif does not contain a gifdb payload"));
}

#[test]
fn test_cli_create_refuses_existing_file() {
    let directory = tempdir().unwrap();
    let db_path = directory.path().join("existing.gif");
    std::fs::write(&db_path, b"not-a-gif").unwrap();

    let output = run_err(&["create", path_str(&db_path)]);
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("existing file is not a valid gif carrier"));
}

#[test]
fn test_cli_insert_rejects_invalid_json() {
    let directory = tempdir().unwrap();
    let db_path = directory.path().join("invalid-json.gif");
    let db_path_string = db_path.to_string_lossy().to_string();
    run_ok(&["create", &db_path_string]);
    run_ok(&[
        "table",
        "create",
        &db_path_string,
        "users",
        "id:u32",
        "name:str",
    ]);

    let output = run_err(&["insert", &db_path_string, "users", "{not-json"]);
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("json error"));
}

#[test]
fn test_cli_can_initialize_existing_heart_gif_carrier() {
    let directory = tempdir().unwrap();
    let target = directory.path().join("heart-carrier.gif");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("heart-smoking-heart.gif");
    std::fs::copy(&fixture, &target).unwrap();
    let target_string = target.to_string_lossy().to_string();

    run_ok(&["create", &target_string, "--name", "heart-db"]);
    run_ok(&[
        "table",
        "create",
        &target_string,
        "users",
        "id:u32",
        "name:str",
    ]);
    run_ok(&[
        "insert",
        &target_string,
        "users",
        r#"{"id":1,"name":"Pavel"}"#,
    ]);

    let get = run_ok(&["get", &target_string, "users", "--where", "id=1"]);
    assert!(get.contains(r#""name":"Pavel""#));
    let verify = run_ok(&["verify", &target_string]);
    assert!(verify.contains("verified"));
}

fn path_str(path: &Path) -> &str {
    path.to_str().unwrap()
}
