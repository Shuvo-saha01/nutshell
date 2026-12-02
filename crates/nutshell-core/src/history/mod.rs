//! Local conversion history (SQLite, ~/.local/share/nutshell/history.db;
//! %LOCALAPPDATA%\Nutshell\history.db on Windows).
//! Never leaves the machine.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Success,
    Failed,
    Cancelled,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Success => "success",
            Status::Failed => "failed",
            Status::Cancelled => "cancelled",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "success" => Status::Success,
            "cancelled" => Status::Cancelled,
            _ => Status::Failed,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: i64,
    /// RFC 3339 timestamp.
    pub created_at: String,
    pub input_path: PathBuf,
    pub input_name: String,
    pub from_format: String,
    pub to_format: String,
    pub outputs: Vec<PathBuf>,
    pub folder: Option<PathBuf>,
    pub status: Status,
    pub error: Option<String>,
}

pub struct NewEntry<'a> {
    pub input_path: &'a Path,
    pub from_format: &'a str,
    pub to_format: &'a str,
    pub outputs: &'a [PathBuf],
    pub folder: Option<&'a Path>,
    pub status: Status,
    pub error: Option<&'a str>,
}

pub struct History {
    conn: Connection,
}

pub fn default_path() -> PathBuf {
    // data_local_dir is ~/.local/share on Linux (same as data_dir) but the
    // non-roaming %LOCALAPPDATA% on Windows: history is machine-specific.
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join(crate::branding::DATA_DIR_NAME).join("history.db")
}

impl History {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS conversions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                created_at TEXT NOT NULL,
                input_path TEXT NOT NULL,
                input_name TEXT NOT NULL,
                from_format TEXT NOT NULL,
                to_format TEXT NOT NULL,
                outputs TEXT NOT NULL,
                folder TEXT,
                status TEXT NOT NULL,
                error TEXT
             );
             CREATE INDEX IF NOT EXISTS idx_conversions_created ON conversions(created_at DESC);",
        )?;
        Ok(History { conn })
    }

    pub fn add(&self, e: NewEntry) -> rusqlite::Result<i64> {
        let name = e.input_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let outputs = serde_json::to_string(e.outputs).unwrap_or_else(|_| "[]".into());
        self.conn.execute(
            "INSERT INTO conversions (created_at, input_path, input_name, from_format, to_format, outputs, folder, status, error)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                chrono::Local::now().to_rfc3339(),
                e.input_path.to_string_lossy(),
                name,
                e.from_format,
                e.to_format,
                outputs,
                e.folder.map(|f| f.to_string_lossy().into_owned()),
                e.status.as_str(),
                e.error,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list(&self, limit: u32, offset: u32) -> rusqlite::Result<Vec<Entry>> {
        self.search("", limit, offset)
    }

    /// Entries whose file name, path or formats contain `query` (case-
    /// insensitive), newest first. An empty query lists everything.
    pub fn search(&self, query: &str, limit: u32, offset: u32) -> rusqlite::Result<Vec<Entry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, created_at, input_path, input_name, from_format, to_format, outputs, folder, status, error
             FROM conversions WHERE ?3 = '' OR input_name LIKE ?4 ESCAPE '\\' OR input_path LIKE ?4 ESCAPE '\\'
                OR from_format LIKE ?4 ESCAPE '\\' OR to_format LIKE ?4 ESCAPE '\\'
             ORDER BY id DESC LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map(params![limit, offset, query.trim(), like_pattern(query)], |r| {
            let outputs: String = r.get(6)?;
            let folder: Option<String> = r.get(7)?;
            let status: String = r.get(8)?;
            Ok(Entry {
                id: r.get(0)?,
                created_at: r.get(1)?,
                input_path: PathBuf::from(r.get::<_, String>(2)?),
                input_name: r.get(3)?,
                from_format: r.get(4)?,
                to_format: r.get(5)?,
                outputs: serde_json::from_str(&outputs).unwrap_or_default(),
                folder: folder.map(PathBuf::from),
                status: Status::parse(&status),
                error: r.get(9)?,
            })
        })?;
        rows.collect()
    }

    /// Number of entries [`search`](Self::search) would find.
    pub fn count_matching(&self, query: &str) -> rusqlite::Result<u32> {
        self.conn.query_row(
            "SELECT COUNT(*) FROM conversions WHERE ?1 = '' OR input_name LIKE ?2 ESCAPE '\\' OR input_path LIKE ?2 ESCAPE '\\'
                OR from_format LIKE ?2 ESCAPE '\\' OR to_format LIKE ?2 ESCAPE '\\'",
            params![query.trim(), like_pattern(query)],
            |r| r.get(0),
        )
    }

    pub fn count(&self) -> rusqlite::Result<u32> {
        self.conn.query_row("SELECT COUNT(*) FROM conversions", [], |r| r.get(0))
    }

    pub fn delete(&self, id: i64) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM conversions WHERE id = ?1", [id]).map(|_| ())
    }

    pub fn clear(&self) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM conversions", [])?;
        // Reclaim space so cleared history really is gone from disk.
        self.conn.execute_batch("VACUUM;")
    }

    /// Keep only the newest `keep` entries.
    pub fn prune(&self, keep: u32) -> rusqlite::Result<()> {
        self.conn
            .execute(
                "DELETE FROM conversions WHERE id NOT IN (SELECT id FROM conversions ORDER BY id DESC LIMIT ?1)",
                [keep],
            )
            .map(|_| ())
    }
}

/// `%query%` for LIKE, with LIKE's wildcards in the query taken literally.
fn like_pattern(query: &str) -> String {
    let q = query.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    format!("%{q}%")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(h: &History, name: &str, status: Status) -> i64 {
        let input = PathBuf::from(format!("/home/u/{name}.pdf"));
        let out = vec![PathBuf::from(format!("/home/u/{name}.png"))];
        h.add(NewEntry {
            input_path: &input,
            from_format: "pdf",
            to_format: "png",
            outputs: &out,
            folder: None,
            status,
            error: (status == Status::Failed).then_some("boom"),
        })
        .unwrap()
    }

    #[test]
    fn add_list_newest_first() {
        let h = History::in_memory().unwrap();
        add(&h, "a", Status::Success);
        add(&h, "b", Status::Failed);
        let l = h.list(10, 0).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].input_name, "b.pdf");
        assert_eq!(l[0].status, Status::Failed);
        assert_eq!(l[0].error.as_deref(), Some("boom"));
        assert_eq!(l[1].outputs, vec![PathBuf::from("/home/u/a.png")]);
        assert!(chrono::DateTime::parse_from_rfc3339(&l[1].created_at).is_ok());
    }

    #[test]
    fn search_by_name_and_format() {
        let h = History::in_memory().unwrap();
        add(&h, "Quarterly report", Status::Success);
        add(&h, "holiday_photo", Status::Success);
        add(&h, "100% done", Status::Failed);
        assert_eq!(h.search("quarterly", 10, 0).unwrap().len(), 1);
        assert_eq!(h.search("PNG", 10, 0).unwrap().len(), 3, "matches the target format");
        assert_eq!(h.count_matching("photo").unwrap(), 1);
        // LIKE wildcards are literal
        assert_eq!(h.count_matching("%").unwrap(), 1);
        assert_eq!(h.count_matching("_photo").unwrap(), 1);
        assert_eq!(h.count_matching("").unwrap(), 3);
        assert_eq!(h.search("  ", 10, 0).unwrap().len(), 3);
        assert!(h.search("nothing-like-this", 10, 0).unwrap().is_empty());
    }

    #[test]
    fn delete_clear_prune() {
        let h = History::in_memory().unwrap();
        let ids: Vec<_> = (0..10).map(|i| add(&h, &format!("f{i}"), Status::Success)).collect();
        h.delete(ids[9]).unwrap();
        assert_eq!(h.count().unwrap(), 9);
        h.prune(3).unwrap();
        let l = h.list(100, 0).unwrap();
        assert_eq!(l.iter().map(|e| e.input_name.as_str()).collect::<Vec<_>>(), ["f8.pdf", "f7.pdf", "f6.pdf"]);
        h.clear().unwrap();
        assert_eq!(h.count().unwrap(), 0);
    }

    #[test]
    fn persists_on_disk() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("h.db");
        {
            let h = History::open(&p).unwrap();
            add(&h, "kept", Status::Cancelled);
        }
        let h = History::open(&p).unwrap();
        assert_eq!(h.list(5, 0).unwrap()[0].status, Status::Cancelled);
    }

    #[test]
    fn pagination() {
        let h = History::in_memory().unwrap();
        for i in 0..25 {
            add(&h, &format!("n{i}"), Status::Success);
        }
        assert_eq!(h.list(10, 20).unwrap().len(), 5);
    }
}
