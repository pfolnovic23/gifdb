use serde_json::json;
use tempfile::tempdir;

use gifdb::format::schema::ColumnDef;
use gifdb::GifDb;

#[test]
fn test_end_to_end_roundtrip_single_table() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("roundtrip.gif");

    let mut db = GifDb::create(&path, Some("roundtrip".to_string())).unwrap();
    db.create_table(
        "users".to_string(),
        vec![
            ColumnDef::parse_spec("id:u32").unwrap(),
            ColumnDef::parse_spec("name:str").unwrap(),
            ColumnDef::parse_spec("email:str").unwrap(),
        ],
    )
    .unwrap();
    db.insert_json_value(
        "users",
        &json!({"id": 1, "name": "Pavel", "email": "p@gifdb.dev"}),
    )
    .unwrap();
    db.insert_json_value(
        "users",
        &json!({"id": 2, "name": "Ana", "email": "a@gifdb.dev"}),
    )
    .unwrap();

    let reopened = GifDb::open(&path).unwrap();
    let rows = reopened.scan_table("users").unwrap();
    let filtered = reopened.query_table("users", "id=2").unwrap();
    let verify = reopened.verify().unwrap();

    assert_eq!(
        rows,
        vec![
            json!({"id": 1, "name": "Pavel", "email": "p@gifdb.dev"}),
            json!({"id": 2, "name": "Ana", "email": "a@gifdb.dev"})
        ]
    );
    assert_eq!(
        filtered,
        vec![json!({"id": 2, "name": "Ana", "email": "a@gifdb.dev"})]
    );
    assert_eq!(verify.data_pages, 2, "expected one page per inserted row");
}
