use iroh::{
    Endpoint, RelayMode, TransportAddr,
    endpoint::{PortmapperConfig, presets},
};
use rusqlite::Connection;
use std::path::Path;

fn open(path: &Path, key_byte: &str) -> Connection {
    let db = Connection::open(path).unwrap();
    db.pragma_update(None, "cipher_log_level", "NONE").unwrap();
    let key = format!("x'{}'", key_byte.repeat(32));
    db.pragma_update(None, "key", key).unwrap();
    db
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w == needle.as_bytes())
}

#[test]
fn sqlcipher_hides_content() {
    let path = std::env::temp_dir().join(format!("birdnest-deps-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);

    let db = open(&path, "a1");
    db.execute_batch("CREATE TABLE t (v TEXT); INSERT INTO t VALUES ('gizli-metin');")
        .unwrap();
    drop(db);

    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.is_empty());
    assert!(!contains(&bytes, "gizli-metin"));
    assert!(!contains(&bytes, "SQLite format 3"));

    let read = |key_byte| {
        open(&path, key_byte).query_row("SELECT v FROM t", [], |r| r.get::<_, String>(0))
    };
    assert_eq!(read("a1").unwrap(), "gizli-metin");
    assert!(read("b2").is_err());

    std::fs::remove_file(&path).unwrap();
}

#[tokio::test]
async fn iroh_binds_without_relay() {
    let endpoint = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .bind()
        .await
        .unwrap();
    let addr = endpoint.addr();
    assert!(addr.addrs.iter().any(|a| matches!(a, TransportAddr::Ip(_))));
    assert!(
        !addr
            .addrs
            .iter()
            .any(|a| matches!(a, TransportAddr::Relay(_)))
    );
    endpoint.close().await;
}
