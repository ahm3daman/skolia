//! The highlight colours and the names the reader gave them.

use rusqlite::params;

use crate::{NotesError, Store};

/// A highlight colour under the name the reader gave it.
#[derive(Debug, Clone, PartialEq)]
pub struct PaletteColor {
    pub name: String,
    pub rgb: [u8; 3],
}

impl Store {
    /// The highlight colours in key order; empty if the reader never changed them.
    pub fn palette(&self) -> Result<Vec<PaletteColor>, NotesError> {
        let mut statement = self
            .conn
            .prepare("SELECT name, color FROM palette ORDER BY slot")?;
        let rows = statement.query_map([], |row| {
            let color: u32 = row.get(1)?;
            let [_, r, g, b] = color.to_be_bytes();
            Ok(PaletteColor {
                name: row.get(0)?,
                rgb: [r, g, b],
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Replaces the stored highlight colours.
    pub fn set_palette(&self, palette: &[PaletteColor]) -> Result<(), NotesError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM palette", [])?;
        for (slot, entry) in palette.iter().enumerate() {
            let [r, g, b] = entry.rgb;
            tx.execute(
                "INSERT INTO palette (slot, name, color) VALUES (?1, ?2, ?3)",
                params![slot as i64, entry.name, u32::from_be_bytes([0, r, g, b])],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_is_kept_in_key_order() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();
        assert_eq!(store.palette().unwrap(), []);
        let color = |name: &str, rgb| PaletteColor {
            name: name.into(),
            rgb,
        };
        let palette = [color("Doubt", [255, 178, 188]), color("é", [0, 1, 2])];
        store.set_palette(&palette).unwrap();
        assert_eq!(store.palette().unwrap(), palette);
        store.set_palette(&palette[1..]).unwrap();
        assert_eq!(store.palette().unwrap(), palette[1..]);
    }
}
