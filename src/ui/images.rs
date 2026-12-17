//! Favicons and extension icons for Direct2D, decoded with WIC from where the
//! UI page loaded them: blumi's Favicons folder (`https://blumi-icons.example/
//! name?v=n`) or a `data:` address. Kept per address; a failed one is
//! remembered too, so the letter shows instead without trying again.

use std::collections::HashMap;

use windows::{
    Win32::{
        Graphics::{
            Direct2D::{ID2D1Bitmap1, ID2D1DeviceContext},
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
                WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
            },
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::Result,
};

pub struct Images {
    wic: Option<IWICImagingFactory>,
    cache: HashMap<String, Option<ID2D1Bitmap1>>,
    /// The device context the bitmaps were made for.
    device: usize,
}

/// The bytes behind an icon address, as the UI page would have fetched them.
pub fn bytes_of(url: &str) -> Option<Vec<u8>> {
    if let Some(rest) = url.strip_prefix("data:") {
        let (head, data) = rest.split_once(',')?;
        if !head.ends_with(";base64") || head.contains("svg") {
            return None; // SVG: WIC can't read it; the letter shows
        }
        return unbase64(data);
    }
    let name = url.strip_prefix("https://blumi-icons.example/")?;
    let name = name.split('?').next()?;
    // Only a plain file name in the Favicons folder.
    if name.is_empty() || name.contains(['/', '\\']) || name.contains("..") {
        return None;
    }
    std::fs::read(crate::store::file("Favicons").join(name)).ok().filter(|b| b.len() < 2 * 1024 * 1024)
}

/// Standard base64, padding optional; None for anything else.
pub fn unbase64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let body = bytes.strip_suffix(b"==").or_else(|| bytes.strip_suffix(b"=")).unwrap_or(&bytes);
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    for chunk in body.chunks(4) {
        if chunk.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= val(c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

impl Images {
    pub fn new() -> Self {
        let wic = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok();
        Images { wic, cache: HashMap::new(), device: 0 }
    }

    /// Bitmaps belong to a device: a new device needs them made again.
    pub fn forget(&mut self) {
        self.cache.clear();
    }

    /// Drawing with `ctx` now: if it's a new one (the old device was lost),
    /// the bitmaps are made again.
    pub fn use_device(&mut self, ctx: &ID2D1DeviceContext) {
        let id = windows::core::Interface::as_raw(ctx) as usize;
        if id != self.device {
            self.device = id;
            self.forget();
        }
    }

    /// The icon at `url` for drawing with `ctx`, or None (then the letter).
    pub fn get(&mut self, ctx: &ID2D1DeviceContext, url: &str) -> Option<ID2D1Bitmap1> {
        if url.is_empty() {
            return None;
        }
        if let Some(b) = self.cache.get(url) {
            return b.clone();
        }
        let b = bytes_of(url).and_then(|bytes| self.decode(ctx, &bytes).ok());
        // Many icons over a long day: keep the cache from growing for ever.
        if self.cache.len() > 600 {
            self.cache.clear();
        }
        self.cache.insert(url.to_string(), b.clone());
        b
    }

    /// Forget the picture at `url` (a page's, big and seen once).
    pub fn drop_url(&mut self, url: &str) {
        self.cache.remove(url);
    }

    fn decode(&self, ctx: &ID2D1DeviceContext, bytes: &[u8]) -> Result<ID2D1Bitmap1> {
        let wic = self.wic.as_ref().ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
        unsafe {
            let stream = wic.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            // An .ico holds several sizes: the largest frame is the sharpest.
            let mut best = decoder.GetFrame(0)?;
            let mut best_w = 0;
            for i in 0..decoder.GetFrameCount().unwrap_or(1).min(16) {
                if let Ok(f) = decoder.GetFrame(i) {
                    let (mut w, mut h) = (0, 0);
                    let _ = f.GetSize(&mut w, &mut h);
                    if w > best_w {
                        best_w = w;
                        best = f;
                    }
                }
            }
            let conv = wic.CreateFormatConverter()?;
            conv.Initialize(&best, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut)?;
            ctx.CreateBitmapFromWicBitmap(&conv, None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_base64_and_refuses_bad_names() {
        assert_eq!(unbase64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(unbase64("aGVsbG8").unwrap(), b"hello");
        assert_eq!(unbase64("Zm9vYmFy").unwrap(), b"foobar");
        assert!(unbase64("a$==").is_none());
        assert_eq!(bytes_of("data:image/png;base64,aGk=").unwrap(), b"hi");
        assert!(bytes_of("data:image/svg+xml;base64,aGk=").is_none());
        assert!(bytes_of("https://blumi-icons.example/../secret.txt?v=1").is_none());
        assert!(bytes_of("https://blumi-icons.example/a/b.png").is_none());
        assert!(bytes_of("https://elsewhere.example/x.png").is_none());
    }
}
