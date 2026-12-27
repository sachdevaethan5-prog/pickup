//! A photo in a conversation, cut out of the picture of the phone's screen. In memory only: it goes
//! to the AI tool that asked and is never written down.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use windows::core::Result;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapEncoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode,
};
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};

use super::engine::Picture;
use super::screen::Frame;
use super::words::open;

/// The longest side: enough to read a screenshot, and small enough to pass on.
const SIDE: f64 = 1000.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Photo {
    pub picture: Picture,
    pub width: u32,
    pub height: u32,
}

/// Each of `parts` of the picture, given as shares of its width and height.
pub async fn cut(picture: &Picture, parts: Vec<Frame>) -> Vec<Option<Photo>> {
    let Ok(bytes) = STANDARD.decode(&picture.base64) else {
        return Vec::new();
    };
    tokio::task::spawn_blocking(move || all(&bytes, &parts))
        .await
        .unwrap_or_default()
}

/// The whole picture is only unpacked once, however many are cut out of it.
fn all(picture: &[u8], parts: &[Frame]) -> Vec<Option<Photo>> {
    match unpack(picture) {
        Ok(whole) => parts.iter().map(|p| one(&whole, p).ok()).collect(),
        Err(_) => vec![None; parts.len()],
    }
}

/// Blue, green, red and nothing for each pixel.
struct Pixels {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

fn unpack(picture: &[u8]) -> Result<Pixels> {
    #[cfg(test)]
    tests::UNPACKED.with(|n| n.set(n.get() + 1));
    let decoder = open(picture)?;
    let bytes = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
            &BitmapTransform::new()?,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()?
        .DetachPixelData()?
        .to_vec();
    Ok(Pixels {
        bytes,
        width: decoder.PixelWidth()?,
        height: decoder.PixelHeight()?,
    })
}

fn one(whole: &Pixels, part: &Frame) -> Result<Photo> {
    let place = |at: f64, long: f64, all: u32| {
        let all = f64::from(all);
        let from = (at * all).round().clamp(0.0, all - 1.0);
        (from as usize, (long * all).round().clamp(1.0, all - from) as usize)
    };
    let ((x, w), (y, h)) = (place(part.x, part.w, whole.width), place(part.y, part.h, whole.height));
    let rows = whole.bytes.chunks_exact(whole.width as usize * 4).skip(y).take(h);
    let bytes = rows.flat_map(|r| &r[x * 4..(x + w) * 4]).copied().collect();
    let smaller = (SIDE / w.max(h) as f64).min(1.0);
    let size = |long: usize| (long as f64 * smaller).round().max(1.0) as u32;
    let (width, height) = (size(w), size(h));
    let cut = Pixels {
        bytes,
        width: w as u32,
        height: h as u32,
    };
    Ok(Photo {
        picture: jpeg(&cut, width, height)?,
        width,
        height,
    })
}

/// The picture with these parts of it, given as shares, painted over.
pub async fn cover(picture: &Picture, parts: Vec<Frame>) -> Option<Picture> {
    let bytes = STANDARD.decode(&picture.base64).ok()?;
    let covered = tokio::task::spawn_blocking(move || {
        let mut whole = unpack(&bytes)?;
        let (w, h) = (whole.width, whole.height);
        for p in parts {
            // A little more than the letters, whose edges stick out.
            let span = |at: f64, long: f64, all: u32| {
                let all = f64::from(all);
                let from = (at * all - 4.0).clamp(0.0, all);
                from as usize..((at + long) * all + 4.0).clamp(from, all) as usize
            };
            for y in span(p.y, p.h, h) {
                let row = span(p.x, p.w, w);
                whole.bytes[(y * w as usize + row.start) * 4..(y * w as usize + row.end) * 4].fill(0);
            }
        }
        jpeg(&whole, w, h)
    });
    covered.await.ok()?.ok()
}

/// As a JPEG, this wide and high.
fn jpeg(pixels: &Pixels, width: u32, height: u32) -> Result<Picture> {
    let out = InMemoryRandomAccessStream::new()?;
    let encoder = BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId()?, &out)?.join()?;
    encoder.SetPixelData(
        BitmapPixelFormat::Bgra8,
        BitmapAlphaMode::Ignore,
        pixels.width,
        pixels.height,
        96.0,
        96.0,
        &pixels.bytes,
    )?;
    let how = encoder.BitmapTransform()?;
    how.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    how.SetScaledWidth(width)?;
    how.SetScaledHeight(height)?;
    encoder.FlushAsync()?.join()?;
    let size = out.Size()? as u32;
    let reader = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut jpeg = vec![0; size as usize];
    reader.ReadBytes(&mut jpeg)?;
    Ok(Picture {
        base64: STANDARD.encode(jpeg),
        mime: "image/jpeg".into(),
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    thread_local! {
        /// How many pictures were unpacked.
        pub static UNPACKED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    #[test]
    fn ten_photos_of_one_picture_unpack_it_once() {
        let part = |n: u32| Frame {
            x: 10.0,
            y: 10.0 + 100.0 * f64::from(n),
            w: 200.0,
            h: 80.0,
        };
        let parts: Vec<_> = (0..10).map(|n| (part(n), 100 + 15 * n as u8)).collect();
        let picture = STANDARD.decode(painted(400, 1100, &parts).base64).unwrap();
        let share = |f: Frame| Frame {
            x: f.x / 400.0,
            y: f.y / 1100.0,
            w: f.w / 400.0,
            h: f.h / 1100.0,
        };
        let shares: Vec<_> = parts.iter().map(|p| share(p.0)).collect();
        let before = UNPACKED.get();
        let cut = all(&picture, &shares);
        assert_eq!(UNPACKED.get() - before, 1);
        // And each is its own.
        for (photo, (_, red)) in cut.iter().zip(&parts) {
            let photo = photo.as_ref().unwrap();
            assert_eq!((photo.width, photo.height), (200, 80));
            let (least, most) = reds(&photo.picture.base64);
            assert!(
                least.abs_diff(*red) < 8 && most.abs_diff(*red) < 8,
                "{red}: {least} {most}"
            );
        }
    }

    /// A made-up picture: grey, with these parts in a red of their own.
    pub fn painted(w: u32, h: u32, parts: &[(Frame, u8)]) -> Picture {
        let mut pixels = vec![128u8; (w * h * 3) as usize];
        for (f, red) in parts {
            for y in f.y.max(0.0) as u32..(f.y + f.h).clamp(0.0, h.into()) as u32 {
                for x in f.x as u32..(f.x + f.w) as u32 {
                    let at = ((y * w + x) * 3) as usize;
                    pixels[at..at + 3].copy_from_slice(&[*red, 0, 0]);
                }
            }
        }
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
        Picture {
            base64: STANDARD.encode(png),
            mime: "image/png".into(),
        }
    }

    /// The reddest and the least red in a picture, so one edge of grey would show.
    pub fn reds(base64: &str) -> (u8, u8) {
        let bitmap = open(&STANDARD.decode(base64).unwrap())
            .unwrap()
            .GetPixelDataAsync()
            .unwrap()
            .join()
            .unwrap()
            .DetachPixelData()
            .unwrap();
        // Blue, green, red, alpha.
        let reds = || bitmap.as_chunks::<4>().0.iter().map(|p| p[2]);
        (reds().min().unwrap(), reds().max().unwrap())
    }

    #[tokio::test]
    async fn a_photo_is_cut_out_and_made_smaller() {
        let part = Frame {
            x: 100.0,
            y: 200.0,
            w: 600.0,
            h: 1500.0,
        };
        let picture = painted(1200, 2000, &[(part, 200)]);
        let share = Frame {
            x: 100.0 / 1200.0,
            y: 0.1,
            w: 0.5,
            h: 0.75,
        };
        let outside = Frame {
            x: 0.9,
            w: 0.5,
            ..share
        };
        let cut = cut(&picture, vec![share, outside]).await;
        let photo = cut[0].as_ref().unwrap();
        assert_eq!((photo.width, photo.height), (400, 1000));
        assert_eq!(photo.picture.mime, "image/jpeg");
        let (least, most) = reds(&photo.picture.base64);
        assert!(least > 170 && most < 220, "{least} {most}");
        let really = open(&STANDARD.decode(&photo.picture.base64).unwrap()).unwrap();
        assert_eq!(
            (really.PixelWidth().unwrap(), really.PixelHeight().unwrap()),
            (400, 1000)
        );
        assert_eq!(cut[1].as_ref().unwrap().width, 80, "never past the edge");
        // Painted over, the red is gone and the rest is as it was.
        let covered = cover(&picture, vec![share]).await.unwrap();
        let (least, most) = reds(&covered.base64);
        assert!(least < 10 && (110..150).contains(&most), "{least} {most}");
        let broken = Picture {
            base64: "AAAA".into(),
            mime: "image/jpeg".into(),
        };
        assert_eq!(super::cut(&broken, vec![share]).await, [None]);
        assert_eq!(cover(&broken, vec![share]).await, None);
    }
}
