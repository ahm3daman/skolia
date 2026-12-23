//! SQLite storage for what the reader leaves on documents, keyed by content hash. Never reads PDF
//! structure, only raw bytes to identify a file.

use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, TransactionBehavior};

mod clips;
mod filter;
mod identity;
mod ink;
mod library;
mod marks;
mod notebook;
mod palette;
mod positions;
mod side;

pub use crate::clips::Clip;
pub use crate::filter::NoteFilter;
pub use crate::identity::{doc_key, Identity};
pub use crate::ink::{Status, StoredStroke};
pub use crate::library::{Entry, Hit, Listing, Query};
pub use crate::marks::PlaceMark;
pub use crate::notebook::Paper;
pub use crate::palette::PaletteColor;
pub use crate::positions::Position;
pub use crate::side::{split_tags, SideNote};

/// Why the database could not be opened, read or written.
#[derive(Debug, thiserror::Error)]
pub enum NotesError {
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("file error: {0}")]
    Io(#[from] io::Error),
}

/// Applied in order; `PRAGMA user_version` counts how many have run.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_positions.sql"),
    include_str!("../migrations/0002_paths.sql"),
    include_str!("../migrations/0003_rotations.sql"),
    include_str!("../migrations/0004_palette.sql"),
    include_str!("../migrations/0005_ink.sql"),
    include_str!("../migrations/0006_identity.sql"),
    include_str!("../migrations/0007_note_anchors.sql"),
    include_str!("../migrations/0008_notebook.sql"),
    include_str!("../migrations/0009_note_filters.sql"),
    include_str!("../migrations/0010_library.sql"),
    include_str!("../migrations/0011_clips.sql"),
    include_str!("../migrations/0012_marks.sql"),
];

/// The open database.
pub struct Store {
    conn: Connection,
}

/// `%APPDATA%/Skolia/skolia.db`, or `None` if Windows gives no app data folder.
pub fn default_db_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("Skolia").join("skolia.db"))
}

impl Store {
    /// Opens (creating if needed) the database at `path` and brings its schema up to date.
    pub fn open(path: &Path) -> Result<Self, NotesError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut conn = Connection::open(path)?;
        // storage.md: WAL mode, so a write no longer blocks readers or waits on a full sync.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Immediate, so two instances starting at once cannot both run a migration.
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let done: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        for (sql, version) in MIGRATIONS.iter().zip(1i64..).skip(done.max(0) as usize) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", version)?;
        }
        tx.commit()?;
        Ok(Self { conn })
    }
}
