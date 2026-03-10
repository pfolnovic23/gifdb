use serde_json::json;
use tempfile::tempdir;

use gifdb::format::schema::ColumnDef;
use gifdb::GifDb;

#[test]
fn test_multi_table_query_and_delete() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("multi.gif");

    let mut db = GifDb::create(&path, None).unwrap();
    db.create_table(
        "users".to_string(),
        vec![
            ColumnDef::parse_spec("id:u32").unwrap(),
            ColumnDef::parse_spec("name:str").unwrap(),
            ColumnDef::parse_spec("active:bool").unwrap(),
        ],
    )
    .unwrap();
    db.create_table(
        "posts".to_string(),
        vec![
            ColumnDef::parse_spec("id:u32").unwrap(),
            ColumnDef::parse_spec("user_id:u32").unwrap(),
            ColumnDef::parse_spec("body:str").unwrap(),
        ],
    )
    .unwrap();
    db.insert_json_value("users", &json!({"id": 1, "name": "Pavel", "active": true}))
        .unwrap();
    db.insert_json_value("users", &json!({"id": 2, "name": "Ana", "active": false}))
        .unwrap();
    db.insert_json_value("posts", &json!({"id": 10, "user_id": 1, "body": "hello"}))
        .unwrap();

    let mut reopened = GifDb::open(&path).unwrap();
    let users_before = reopened
        .query_table("users", "active=false OR id=1")
        .unwrap();
    let deleted = reopened.delete_where("users", "id=2").unwrap();
    let posts = reopened.scan_table("posts").unwrap();
    let users_after = reopened.scan_table("users").unwrap();

    assert_eq!(deleted, 1);
    assert_eq!(
        users_before,
        vec![
            json!({"id": 1, "name": "Pavel", "active": true}),
            json!({"id": 2, "name": "Ana", "active": false})
        ]
    );
    assert_eq!(
        posts,
        vec![json!({"id": 10, "user_id": 1, "body": "hello"})]
    );
    assert_eq!(
        users_after,
        vec![json!({"id": 1, "name": "Pavel", "active": true})]
    );
    assert_eq!(
        reopened.list_tables(),
        vec!["users".to_string(), "posts".to_string()]
    );
}
