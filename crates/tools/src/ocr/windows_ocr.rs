//! The OCR that is part of Windows.

use engine::{Progress, Scan};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

use super::{ReadWord, Reader, Reading};

/// Windows.Media.Ocr, for English.
pub(super) struct WindowsOcr {
    engine: OcrEngine,
    largest_side: u32,
}

impl WindowsOcr {
    /// Or why there is none.
    pub(super) fn new() -> Result<Self, String> {
        Self::start().map_err(|e| e.message())?
    }

    fn start() -> windows::core::Result<Result<Self, String>> {
        for language in OcrEngine::AvailableRecognizerLanguages()? {
            if language.LanguageTag()?.to_string_lossy().starts_with("en") {
                return Ok(Ok(Self {
                    engine: OcrEngine::TryCreateFromLanguage(&language)?,
                    largest_side: OcrEngine::MaxImageDimension()?,
                }));
            }
        }
        Ok(Err("it has no OCR for English".into()))
    }

    fn recognise(&self, picture: &Scan) -> windows::core::Result<Reading> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(&picture.grey)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Gray8,
            picture.width as i32,
            picture.height as i32,
        )?;
        // Never cancelled: the engine would stay busy with the page all the same.
        let result = self.engine.RecognizeAsync(&bitmap)?.join()?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            let mut words = Vec::new();
            for word in line.Words()? {
                let r = word.BoundingRect()?;
                words.push(ReadWord {
                    text: word.Text()?.to_string_lossy(),
                    rect: [r.X, r.Y, r.X + r.Width, r.Y + r.Height],
                });
            }
            lines.push(words);
        }
        // None is given where no text is found.
        let lean = result.TextAngle().and_then(|angle| angle.Value());
        Ok(Reading {
            lean: lean.unwrap_or(0.0) as f32,
            lines,
        })
    }
}

impl Reader for WindowsOcr {
    fn largest_side(&self) -> u32 {
        self.largest_side
    }

    fn read(&self, picture: &Scan, _: &Progress) -> Result<Reading, String> {
        self.recognise(picture).map_err(|e| e.message())
    }
}
