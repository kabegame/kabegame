use rusqlite::Connection;

/// v029 已在执行名称迁移前删除旧的全局名称唯一索引；本迁移负责清理已经越过
/// v029、但仍携带该索引的数据库——留着它会让用户以后在不同层级建同名画册时
/// 触发 UNIQUE constraint。
pub fn up(conn: &Connection) -> Result<(), String> {
    conn.execute_batch("DROP INDEX IF EXISTS idx_albums_name_ci;")
        .map_err(|e| format!("v054 drop legacy global album name index: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_legacy_index_idempotently() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"
CREATE TABLE albums (
    id        TEXT PRIMARY KEY,
    name      TEXT NOT NULL,
    parent_id TEXT
);
CREATE UNIQUE INDEX idx_albums_name_ci ON albums(LOWER(name));
"#,
        )
        .unwrap();

        up(&conn).unwrap();
        up(&conn).unwrap();

        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_albums_name_ci'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }
}
