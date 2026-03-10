use serde_json::json;
use tempfile::tempdir;

use gifdb::format::constants::DATA_HEADER_LEN;
use gifdb::format::schema::ColumnDef;
use gifdb::gif::codec::GifCodec;
use gifdb::GifDb;

#[test]
fn test_verify_detects_corrupted_data_page() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("corrupt.gif");

    let mut db = GifDb::create(&path, None).unwrap();
    db.create_table(
        "users".to_string(),
        vec![
            ColumnDef::parse_spec("id:u32").unwrap(),
            ColumnDef::parse_spec("name:str").unwrap(),
        ],
    )
    .unwrap();
    db.insert_json_value("users", &json!({"id": 1, "name": "Pavel"}))
        .unwrap();

    let carrier = GifCodec::load_carrier(&path).unwrap();
    let mut frames = carrier.db_frames.unwrap();
    frames[3][DATA_HEADER_LEN] ^= 0xFF;
    GifCodec::write_carrier(&path, &carrier.carrier_bytes, &frames).unwrap();

    let reopened = GifDb::open(&path).unwrap();
    assert!(
        reopened.verify().is_err(),
        "verify should fail after payload corruption"
    );
}
