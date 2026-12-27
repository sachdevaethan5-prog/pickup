//! The words on a picture of the phone's screen, for apps that don't let the phone say what's on
//! it (Duo Mobile is one). Windows' own text recognition reads them, on this PC and from memory.
//!
//! It gives words and where they are, and nothing else: not which app it is, what's a button, or
//! what's greyed out. So this is only enough for the owner's own click in the sign-in window. The
//! gate never lets an AI tool touch a screen that was read this way.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

use super::engine::Picture;
use super::screen::{Frame, Item, Screen, WORDS};
use super::Trouble;

/// One word and its place, in the picture's own pixels.
type Word = (String, Frame);

pub async fn read(picture: &Picture) -> Result<Screen, Trouble> {
    let bytes = STANDARD.decode(&picture.base64).map_err(|_| Trouble::Engine)?;
    let read = tokio::task::spawn_blocking(move || recognize(&bytes)).await;
    match read {
        Ok(Ok((width, height, lines))) => Ok(Screen {
            width,
            height,
            items: lines.iter().flat_map(|l| pieces(l)).collect(),
            from_picture: true,
            moved: None,
            ..Screen::default()
        }),
        Ok(Err(e)) => {
            log::warn!("phone screen: Windows couldn't read the picture: {}", e.code());
            Err(Trouble::NoList)
        }
        Err(_) => Err(Trouble::NoList),
    }
}

/// A picture, from memory.
pub fn open(picture: &[u8]) -> windows::core::Result<BitmapDecoder> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(picture)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    BitmapDecoder::CreateAsync(&stream)?.join()
}

fn recognize(picture: &[u8]) -> windows::core::Result<(f64, f64, Vec<Vec<Word>>)> {
    let bitmap = open(picture)?
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)?
        .join()?;
    // The buttons are looked for in English. Windows without it may still read them.
    let engine = Language::CreateLanguage(&HSTRING::from("en-US"))
        .and_then(|l| OcrEngine::TryCreateFromLanguage(&l))
        .or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())?;
    let mut lines = Vec::new();
    for line in engine.RecognizeAsync(&bitmap)?.join()?.Lines()? {
        let mut words = Vec::new();
        for w in line.Words()? {
            let r = w.BoundingRect()?;
            let frame = Frame {
                x: r.X.into(),
                y: r.Y.into(),
                w: r.Width.into(),
                h: r.Height.into(),
            };
            words.push((w.Text()?.to_string(), frame));
        }
        lines.push(words);
    }
    Ok((bitmap.PixelWidth()?.into(), bitmap.PixelHeight()?.into(), lines))
}

/// Windows makes one line of everything at one height, so two buttons side by side come as
/// "Deny Approve". A gap wider than the letters are tall is where one thing ends.
fn pieces(line: &[Word]) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for (text, f) in line {
        match out.last_mut() {
            Some(i) if f.x - (i.frame.x + i.frame.w) <= f.h.max(i.frame.h) => {
                i.label = format!("{} {text}", i.label);
                let (top, bottom) = (i.frame.y.min(f.y), (i.frame.y + i.frame.h).max(f.y + f.h));
                i.frame = Frame {
                    x: i.frame.x,
                    y: top,
                    w: f.x + f.w - i.frame.x,
                    h: bottom - top,
                };
            }
            _ => out.push(Item {
                kind: WORDS.into(),
                label: text.clone(),
                frame: *f,
                enabled: true,
                ..Item::default()
            }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_buttons_side_by_side_are_two_things() {
        let word = |t: &str, x: f64, w: f64| {
            let frame = Frame {
                x,
                y: 700.0,
                w,
                h: 20.0,
            };
            (t.to_string(), frame)
        };
        let line = [
            word("Not", 20.0, 30.0),
            word("me", 56.0, 26.0),
            word("Approve", 240.0, 80.0),
        ];
        let found = pieces(&line);
        let labels: Vec<_> = found.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Not me", "Approve"]);
        assert_eq!((found[0].frame.x, found[0].frame.w), (20.0, 62.0));
        assert!(pieces(&[]).is_empty());
    }

    /// A made-up request, drawn for this test. Skips itself on a Windows with no text recognition.
    #[tokio::test]
    async fn windows_reads_a_made_up_request() {
        let picture = Picture {
            base64: STANDARD.encode(include_bytes!("made-up-request.jpg")),
            mime: "image/jpeg".into(),
        };
        if OcrEngine::TryCreateFromUserProfileLanguages().is_err() {
            eprintln!("skipped: Windows has no text recognition here");
            return;
        }
        let s = read(&picture).await.unwrap();
        assert!(s.from_picture && s.apps.is_empty());
        let find = |l: &str| {
            s.items
                .iter()
                .find(|i| i.label == l)
                .unwrap_or_else(|| panic!("no {l}: {:?}", s.items))
        };
        let share = |l: &str| {
            let (x, y) = find(l).frame.center();
            (x / s.width, y / s.height)
        };
        let (deny, approve) = (share("Deny"), share("Approve"));
        assert!(
            (0.15..0.35).contains(&deny.0) && (0.65..0.85).contains(&approve.0),
            "{deny:?} {approve:?}"
        );
        assert!((0.8..0.95).contains(&deny.1) && (0.8..0.95).contains(&approve.1));
    }
}
