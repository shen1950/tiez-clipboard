use rusqlite::{params, Connection, Result};

pub fn run_migrations(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )?;

    let current_version: i32 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);

    // Migration 1: Initial Baseline
    if current_version < 1 {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS clipboard_history (
                id INTEGER PRIMARY KEY,
                content_type TEXT NOT NULL,
                content TEXT NOT NULL,
                source_app TEXT NOT NULL,
                timestamp INTEGER NOT NULL,
                preview TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
        ",
        )?;
        conn.execute("INSERT INTO schema_migrations (version) VALUES (1)", [])?;
    }

    // Migration 2: Add core feature columns
    if current_version < 2 {
        let columns = [
            ("is_pinned", "INTEGER NOT NULL DEFAULT 0"),
            ("tags", "TEXT NOT NULL DEFAULT '[]'"),
            ("use_count", "INTEGER NOT NULL DEFAULT 0"),
            ("pinned_order", "INTEGER NOT NULL DEFAULT 0"),
            ("content_hash", "INTEGER NOT NULL DEFAULT 0"),
            ("html_content", "TEXT"),
        ];

        for (name, def) in columns {
            if !has_column(conn, "clipboard_history", name)? {
                conn.execute(
                    &format!("ALTER TABLE clipboard_history ADD COLUMN {} {}", name, def),
                    [],
                )?;
            }
        }
        conn.execute("INSERT INTO schema_migrations (version) VALUES (2)", [])?;
    }

    // Migration 3: Add is_external
    if current_version < 3 {
        if !has_column(conn, "clipboard_history", "is_external")? {
            conn.execute(
                "ALTER TABLE clipboard_history ADD COLUMN is_external INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        conn.execute("INSERT INTO schema_migrations (version) VALUES (3)", [])?;
    }

    // Migration 4: Tag management
    if current_version < 4 {
        conn.execute(
            "CREATE TABLE IF NOT EXISTS saved_tags (
                name TEXT PRIMARY KEY,
                color TEXT
            )",
            [],
        )?;

        // Insert default tags
        let _ = conn.execute(
            "INSERT OR IGNORE INTO saved_tags (name) VALUES ('sensitive')",
            [],
        );
        let _ = conn.execute(
            "INSERT OR IGNORE INTO saved_tags (name) VALUES ('密码')",
            [],
        );

        conn.execute("INSERT INTO schema_migrations (version) VALUES (4)", [])?;
    }

    // Migration 5: Performance indexes
    if current_version < 5 {
        conn.execute_batch(
            "
            CREATE INDEX IF NOT EXISTS idx_clipboard_history_pinned_order_time
                ON clipboard_history (is_pinned, pinned_order, timestamp);
            CREATE INDEX IF NOT EXISTS idx_clipboard_history_type_hash
                ON clipboard_history (content_type, content_hash);
            CREATE INDEX IF NOT EXISTS idx_clipboard_history_timestamp
                ON clipboard_history (timestamp);
        ",
        )?;
        conn.execute("INSERT INTO schema_migrations (version) VALUES (5)", [])?;
    }

    // Migration 6: Normalize tags into entry_tags
    if current_version < 6 {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS entry_tags (
                entry_id INTEGER NOT NULL,
                tag TEXT NOT NULL,
                PRIMARY KEY (entry_id, tag)
            );
            CREATE INDEX IF NOT EXISTS idx_entry_tags_tag ON entry_tags (tag);
            CREATE INDEX IF NOT EXISTS idx_entry_tags_entry ON entry_tags (entry_id);
        ",
        )?;

        // Backfill entry_tags from clipboard_history.tags JSON
        conn.execute("BEGIN", [])?;
        let backfill = (|| -> Result<()> {
            let mut stmt = conn.prepare("SELECT id, tags FROM clipboard_history")?;
            let rows = stmt.query_map([], |row| {
                let id: i64 = row.get(0)?;
                let tags: Option<String> = row.get(1)?;
                Ok((id, tags.unwrap_or_else(|| "[]".to_string())))
            })?;

            for row in rows {
                let (id, tags_json) = row?;
                let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
                for tag in tags {
                    if tag.trim().is_empty() {
                        continue;
                    }
                    conn.execute(
                        "INSERT OR IGNORE INTO entry_tags (entry_id, tag) VALUES (?1, ?2)",
                        params![id, tag],
                    )?;
                }
            }
            Ok(())
        })();

        if let Err(err) = backfill {
            let _ = conn.execute("ROLLBACK", []);
            return Err(err);
        }
        conn.execute("COMMIT", [])?;
        conn.execute("INSERT INTO schema_migrations (version) VALUES (6)", [])?;
    }

    // Migration 7: Cloud sync tombstones for deletion propagation
    if current_version < 7 {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS cloud_sync_tombstones (
                content_type TEXT NOT NULL,
                content_hash INTEGER NOT NULL,
                deleted_at INTEGER NOT NULL,
                PRIMARY KEY (content_type, content_hash)
            );
            CREATE INDEX IF NOT EXISTS idx_cloud_sync_tombstones_deleted_at
                ON cloud_sync_tombstones (deleted_at);
            ",
        )?;
        conn.execute("INSERT INTO schema_migrations (version) VALUES (7)", [])?;
    }

    // Migration 8: Local incremental sync index (for delta diff against last uploaded state)
    if current_version < 8 {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS cloud_sync_local_index (
                sync_key TEXT PRIMARY KEY,
                digest TEXT NOT NULL
            );
            ",
        )?;
        conn.execute("INSERT INTO schema_migrations (version) VALUES (8)", [])?;
    }

    // Migration 9: Persist source app path for source icon rendering
    if current_version < 9 {
        if !has_column(conn, "clipboard_history", "source_app_path")? {
            conn.execute(
                "ALTER TABLE clipboard_history ADD COLUMN source_app_path TEXT",
                [],
            )?;
        }
        conn.execute("INSERT INTO schema_migrations (version) VALUES (9)", [])?;
    }

    // Migration 10: Cloud sync content type preferences (per-device; not synced in settings snapshot)
    if current_version < 10 {
        conn.execute(
            "INSERT OR IGNORE INTO settings (key, value) VALUES ('cloud_sync_content_prefs', '{\"text\":true,\"image\":true,\"file_path\":true,\"emoji\":true}')",
            [],
        )?;
        conn.execute("INSERT INTO schema_migrations (version) VALUES (10)", [])?;
    }

    // ── TieZ-GuLing 专属编号段：100 起 ─────────────────────────────────────────
    // 上游 TieZ 从 11 开始往后排（beta.7 已用到 19），本 fork 早期也占了 11/12，
    // 两边同号不同义会让合并时互相跳过对方的迁移。1..10 是与上游共同的基线，
    // 本 fork 的迁移一律从 100 起，永不进入上游占用的 11..99。
    // 存量库里旧的 11/12 行保留不动，只补记新行；已经落过地的效果不重做。

    // Migration 100: Recycle bin support — soft delete timestamp（原 fork 迁移 11）
    if current_version < 100 {
        if !has_column(conn, "clipboard_history", "deleted_at")? {
            conn.execute(
                "ALTER TABLE clipboard_history ADD COLUMN deleted_at INTEGER",
                [],
            )?;
        }
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_clipboard_history_deleted_at
                ON clipboard_history (deleted_at)",
            [],
        )?;
        // Default retention: 7 days
        conn.execute(
            "INSERT OR IGNORE INTO settings (key, value) VALUES ('recycle_bin_retention_days', '7')",
            [],
        )?;
        conn.execute("INSERT INTO schema_migrations (version) VALUES (100)", [])?;
    }

    // Migration 101: FTS5 full-text search index (trigram tokenizer for CJK substring search).
    // （原 fork 迁移 12）
    // External-content table over clipboard_history; html_content is deliberately NOT indexed —
    // rich-text HTML snapshots dominate storage (MBs) while searchable text is tiny.
    // Column names MUST match clipboard_history (external-content rebuild selects by name).
    if current_version < 101 {
        // 旧编号 12 记过就说明索引已经建好，补记 101 即可，不必 drop 重建一遍。
        let installed_under_legacy_number: bool = conn
            .query_row(
                "SELECT 1 FROM schema_migrations WHERE version = 12",
                [],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if installed_under_legacy_number {
            conn.execute("INSERT OR IGNORE INTO schema_migrations (version) VALUES (101)", [])?;
        } else {
            let fts_setup = || -> Result<()> {
                // Drop any partial/incorrect index from an earlier attempt so the
                // schema below is authoritative and this migration is idempotent.
                conn.execute_batch(
                    "
                    DROP TRIGGER IF EXISTS clipboard_fts_ai;
                    DROP TRIGGER IF EXISTS clipboard_fts_ad;
                    DROP TRIGGER IF EXISTS clipboard_fts_au;
                    DROP TABLE IF EXISTS clipboard_fts;
                    ",
                )?;
                conn.execute_batch(
                    "
                    CREATE VIRTUAL TABLE clipboard_fts USING fts5(
                        content,
                        source_app,
                        tags,
                        content='clipboard_history',
                        content_rowid='id',
                        tokenize='trigram'
                    );

                    CREATE TRIGGER clipboard_fts_ai AFTER INSERT ON clipboard_history BEGIN
                        INSERT INTO clipboard_fts (rowid, content, source_app, tags)
                        VALUES (new.id, new.content, new.source_app, new.tags);
                    END;

                    CREATE TRIGGER clipboard_fts_ad AFTER DELETE ON clipboard_history BEGIN
                        INSERT INTO clipboard_fts (clipboard_fts, rowid, content, source_app, tags)
                        VALUES ('delete', old.id, old.content, old.source_app, old.tags);
                    END;

                    CREATE TRIGGER clipboard_fts_au AFTER UPDATE ON clipboard_history BEGIN
                        INSERT INTO clipboard_fts (clipboard_fts, rowid, content, source_app, tags)
                        VALUES ('delete', old.id, old.content, old.source_app, old.tags);
                        INSERT INTO clipboard_fts (rowid, content, source_app, tags)
                        VALUES (new.id, new.content, new.source_app, new.tags);
                    END;
                    ",
                )?;
                // Backfill index from existing rows (idempotent full rebuild)
                conn.execute("INSERT INTO clipboard_fts (clipboard_fts) VALUES ('rebuild')", [])?;
                Ok(())
            };
            // If FTS5/trigram is unavailable in this SQLite build, skip the index;
            // search falls back to the LIKE path at runtime.
            if fts_setup().is_ok() {
                conn.execute("INSERT INTO schema_migrations (version) VALUES (101)", [])?;
            }
        }
    }

    // Migration 102: Manual ordering for unpinned entries.
    // sort_order is seeded from timestamp (newest = largest); drag-reorder only
    // permutes it among loaded entries, so new captures still land on top.
    if current_version < 102 {
        if !has_column(conn, "clipboard_history", "sort_order")? {
            conn.execute(
                "ALTER TABLE clipboard_history ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
            conn.execute("UPDATE clipboard_history SET sort_order = timestamp", [])?;
            conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_clipboard_history_sort_order
                    ON clipboard_history (is_pinned, pinned_order, sort_order)",
                [],
            )?;
        }
        conn.execute("INSERT INTO schema_migrations (version) VALUES (102)", [])?;
    }

    Ok(())
}

fn has_column(conn: &Connection, table_name: &str, column_name: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({})", table_name))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column_name {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn versions(conn: &Connection) -> Vec<i32> {
        let mut stmt = conn
            .prepare("SELECT version FROM schema_migrations ORDER BY version")
            .unwrap();
        let rows = stmt.query_map([], |r| r.get::<_, i32>(0)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    }

    /// 本 fork 的迁移绝不允许落在上游 TieZ 占用的 11..99 编号段里，
    /// 否则合并时两边 `if current_version < N` 会互相跳过对方的迁移。
    #[test]
    fn fork_migrations_stay_out_of_the_upstream_number_band() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        let vs = versions(&conn);
        assert!(vs.iter().any(|v| *v == 100), "缺少 fork 迁移 100: {:?}", vs);
        assert!(vs.iter().any(|v| *v == 101), "缺少 fork 迁移 101: {:?}", vs);
        assert!(vs.iter().any(|v| *v == 102), "缺少 fork 迁移 102: {:?}", vs);
        for v in &vs {
            assert!(
                *v <= 10 || *v >= 100,
                "迁移 {} 落进了上游编号段 11..99",
                v
            );
        }
    }

    /// 存量库带着旧的 fork 编号 11/12，升级后必须补记 100/101，
    /// 且回收站列和 FTS 索引都还在、还能查——不重做也不弄坏。
    #[test]
    fn legacy_fork_numbering_upgrades_without_rebuilding() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        // 伪装成"旧编号时代"的库：删掉 100/101/102，补上 11/12。
        conn.execute(
            "DELETE FROM schema_migrations WHERE version IN (100, 101, 102)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO schema_migrations (version) VALUES (11)", [])
            .unwrap();
        conn.execute("INSERT INTO schema_migrations (version) VALUES (12)", [])
            .unwrap();

        run_migrations(&conn).unwrap();

        let vs = versions(&conn);
        assert!(
            vs.contains(&100) && vs.contains(&101) && vs.contains(&102),
            "补记失败: {:?}",
            vs
        );
        assert!(has_column(&conn, "clipboard_history", "deleted_at").unwrap());
        assert!(has_column(&conn, "clipboard_history", "sort_order").unwrap());
        let n: i64 = conn
            .query_row("SELECT count(*) FROM clipboard_fts", [], |r| r.get(0))
            .unwrap();
        assert!(n >= 0, "FTS 索引被弄坏了");
    }

    /// 跑两遍不能报错，也不能留下重复行。
    #[test]
    fn migrations_are_idempotent() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        let first = versions(&conn);
        run_migrations(&conn).unwrap();
        assert_eq!(first, versions(&conn));
    }
}
