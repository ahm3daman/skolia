//! Reading the LaTeX of an equation in a picture (F5.7, ADR-0018).

use engine::{Progress, Scan};
use thiserror::Error;

mod pix2text;
mod tidy;

pub use pix2text::Pix2Text;

/// Why an equation was not read.
#[derive(Debug, Error, PartialEq)]
pub enum LatexError {
    #[error("cancelled")]
    Cancelled,
    /// The model or its runtime cannot be used, and why.
    #[error("{0}")]
    Unavailable(String),
    #[error("this is too long to read at once; box a smaller part of it")]
    TooLong,
    #[error("no equation was found in the box")]
    Nothing,
    #[error("the equation model failed: {0}")]
    Failed(String),
}

/// A model that reads equations. Another one takes its place by implementing this.
pub trait Model {
    /// The LaTeX of the one equation in `picture`, dark on light, without dollars round it.
    /// Counts the pieces written in `progress`. Blocks for a second or more, so call it from a
    /// worker.
    fn read(&mut self, picture: &Scan, progress: &Progress) -> Result<String, LatexError>;
}

#[cfg(test)]
mod tests;
