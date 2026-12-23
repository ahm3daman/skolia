//! The raw Pdfium calls, for what `pdfium-render` does not offer. The only `unsafe` code in this
//! crate.

mod appearance;
mod ink;

pub(crate) use appearance::{finish, Finish};
