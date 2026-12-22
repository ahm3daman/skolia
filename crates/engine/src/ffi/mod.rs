//! The raw Pdfium calls, for what `pdfium-render` does not offer. The only `unsafe` code in this
//! crate.

mod appearance;

pub(crate) use appearance::set_appearance;
