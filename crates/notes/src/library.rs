//! The library: every file opened before, with its title, folder and tags, and search over those
//! and its side notes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};

use crate::{split_tags, NotesError, Store};

/// What the list is narrowed to; every part that is set must match.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    /// Looked for in the title, the file name and the side notes, ignoring case.
    pub text: String,
    pub folder: Option<String>,
    pub tag: Option<String>,
}

/// A side note the search text was found in.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub page: u32,
    /// The line it was found on.
    pub snippet: String,
}

/// One file in the library.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub key: String,
    pub path: PathBuf,
    /// The PDF's own title; empty if it has none or was last opened before titles were read.
    pub title: String,
    /// Empty for none.
    pub folder: String,
    /// As typed, separated by commas.
    pub tags: String,
    /// The file is not at `path` now.
    pub missing: bool,
    pub hits: Vec<Hit>,
}

/// The files matching a [`Query`], and every folder and tag there is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listing {
    /// Most recently read first.
    pub entries: Vec<Entry>,
    pub folders: Vec<String>,
    pub tags: Vec<String>,
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Store {
    /// Records the title read from the document; empty if it has none.
    pub fn set_title(&self, key: &str, title: &str) -> Result<(), NotesError> {
        self.conn.execute(
            "INSERT INTO library (doc_hash, title) VALUES (?1, ?2)
             ON CONFLICT (doc_hash) DO UPDATE SET title = excluded.title",
            params![key, title.trim()],
        )?;
        Ok(())
    }

    /// Files the document under `folder` (empty for none) and gives it `tags`.
    pub fn set_labels(&self, key: &str, folder: &str, tags: &str) -> Result<(), NotesError> {
        self.conn.execute(
            "INSERT INTO library (doc_hash, folder, tags) VALUES (?1, ?2, ?3)
             ON CONFLICT (doc_hash) DO UPDATE SET folder = excluded.folder, tags = excluded.tags",
            params![key, folder.trim(), tags],
        )?;
        Ok(())
    }

    /// The key of what the file at `path`, as listed, was last seen to hold.
    pub fn key_at(&self, path: &Path) -> Result<Option<String>, NotesError> {
        Ok(self
            .conn
            .query_row(
                "SELECT doc_hash FROM files WHERE path = ?1",
                [path.to_string_lossy()],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Drops the file at `path` from the library and the recent files. What is kept for its
    /// content stays, and comes back if the file is opened again.
    pub fn forget(&self, path: &Path) -> Result<(), NotesError> {
        let path = path.to_string_lossy();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM files WHERE path = ?1", [&path])?;
        tx.execute("DELETE FROM asks WHERE path = ?1", [&path])?;
        tx.execute(
            "UPDATE positions SET path = NULL WHERE path = ?1 COLLATE NOCASE",
            [&path],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The library as narrowed by `query`. Looks each file up on disk, so call it from a worker.
    pub fn library(&self, query: &Query) -> Result<Listing, NotesError> {
        // Matched here rather than with `LIKE`, which ignores case for ASCII letters only.
        let wanted = query.text.trim().to_lowercase();
        let found = |text: &str| text.to_lowercase().contains(&wanted);
        let mut statement = self.conn.prepare(
            "SELECT f.path, f.doc_hash, IFNULL(l.title, ''), IFNULL(l.folder, ''),
                    IFNULL(l.tags, '')
             FROM files f
             LEFT JOIN positions p ON p.doc_hash = f.doc_hash
             LEFT JOIN library l ON l.doc_hash = f.doc_hash
             -- Not a file that was looked at but never opened, such as a broken one.
             WHERE p.doc_hash IS NOT NULL OR l.doc_hash IS NOT NULL
             ORDER BY p.updated_at DESC, f.path",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Entry {
                path: PathBuf::from(row.get::<_, String>(0)?),
                key: row.get(1)?,
                title: row.get(2)?,
                folder: row.get(3)?,
                tags: row.get(4)?,
                missing: false,
                hits: Vec::new(),
            })
        })?;

        let mut listing = Listing::default();
        // Keyed in lower case: names that differ only by case are one, as when narrowing.
        let (mut folders, mut tags) = (BTreeMap::new(), BTreeMap::new());
        let name_once = |names: &mut BTreeMap<String, String>, name: &str| {
            names
                .entry(name.to_lowercase())
                .or_insert_with(|| name.to_owned());
        };
        for row in rows {
            let mut entry = row?;
            if !entry.folder.is_empty() {
                name_once(&mut folders, &entry.folder);
            }
            for tag in split_tags(&entry.tags) {
                name_once(&mut tags, tag);
            }
            if query
                .folder
                .as_ref()
                .is_some_and(|f| !same(f, &entry.folder))
                || query
                    .tag
                    .as_ref()
                    .is_some_and(|t| !split_tags(&entry.tags).any(|own| same(own, t)))
            {
                continue;
            }
            if !wanted.is_empty() {
                for note in self.notes(&entry.key)? {
                    let mut lines = note.body.lines().chain(note.quote.lines());
                    let line = lines.find(|line| found(line)).map(str::to_owned);
                    let line = line.or_else(|| note.tags().find(|t| found(t)).map(str::to_owned));
                    if let Some(snippet) = line {
                        entry.hits.push(Hit {
                            page: note.page,
                            snippet,
                        });
                    }
                }
                let name = entry.path.file_name().map(|n| n.to_string_lossy());
                if entry.hits.is_empty() && !found(&entry.title) && !name.is_some_and(|n| found(&n))
                {
                    continue;
                }
            }
            entry.missing = !entry.path.is_file();
            listing.entries.push(entry);
        }
        listing.folders = folders.into_values().collect();
        listing.tags = tags.into_values().collect();
        Ok(listing)
    }
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
