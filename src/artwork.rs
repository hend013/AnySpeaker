//! Decode artwork supplied by the desktop player. Only a freshly encoded preview
//! leaves the PC. Paths, URLs, image metadata and original bytes stay private.
use gio::glib;
use image::{
    codecs::jpeg::JpegEncoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits,
};
use std::{
    fs::OpenOptions,
    io::{Cursor, Read},
    os::unix::fs::OpenOptionsExt,
};

pub const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_JPEG: usize = 48 * 1024;
// A percent-encoded Linux path can triple in length.
const MAX_FILE_URI: usize = "file://".len() + 3 * 4096;

pub fn thumbnail(uri: &str) -> Option<String> {
    if let Some(data) = uri.strip_prefix("data:") {
        let (kind, body) = data.split_once(',')?;
        if !(kind.eq_ignore_ascii_case("image/png;base64")
            || kind.eq_ignore_ascii_case("image/jpeg;base64"))
            || body.len() > MAX_BYTES.div_ceil(3) * 4
            || body.contains('\0')
        {
            return None;
        }
        return encode(&glib::base64_decode(body));
    }
    if !uri.starts_with("file:/") || uri.len() > MAX_FILE_URI || uri.contains(['\0', '?', '#']) {
        return None;
    }
    let (path, host) = glib::filename_from_uri(uri).ok()?;
    if host.is_some()
        || !path.is_absolute()
        || path.as_os_str().as_encoded_bytes().starts_with(b"//")
    {
        return None;
    }
    let path = path.canonicalize().ok()?;
    if ["/dev", "/proc", "/sys"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
        || !path.is_file()
    {
        return None;
    }
    // The player may replace a cache entry between the check and the open.
    // Never block on a pipe or follow a replacement symlink.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || !(1..=MAX_BYTES as u64).contains(&meta.len()) {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    encode(&bytes)
}

pub(super) fn encode(bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let format = image::guess_format(bytes).ok()?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().ok()?;
    limits.reserve(decoder.total_bytes()).ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut cover = DynamicImage::from_decoder(decoder).ok()?;
    // Thumbnail averages each channel independently. Composite first so
    // RGB hidden behind transparent pixels cannot tint adjacent artwork.
    if cover.color().has_alpha() {
        let mut pixels = cover.into_rgba8();
        for pixel in pixels.pixels_mut() {
            let alpha = u16::from(pixel[3]);
            if alpha != 255 {
                for (channel, bg) in pixel.0[..3].iter_mut().zip([36, 35, 33]) {
                    *channel =
                        ((u16::from(*channel) * alpha + bg * (255 - alpha) + 127) / 255) as u8;
                }
                pixel[3] = 255;
            }
        }
        cover = DynamicImage::ImageRgba8(pixels);
    }
    if cover.width().max(cover.height()) > 384 {
        cover = cover.thumbnail(384, 384);
    }
    cover.apply_orientation(orientation);
    for (edge, quality) in [(384, 84), (256, 76), (160, 68)] {
        if cover.width().max(cover.height()) > edge {
            cover = cover.thumbnail(edge, edge);
        }
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, quality)
            .encode_image(&cover)
            .ok()?;
        if jpeg.len() <= MAX_JPEG {
            return Some(glib::base64_encode(&jpeg).into());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    const ICON: &[u8] = include_bytes!("../assets/anyspeaker.png");

    #[test]
    fn file_and_embedded_covers_send_only_jpeg_pixels() {
        let path = std::path::Path::new(file!()).canonicalize().unwrap();
        let icon = path.parent().unwrap().join("../assets/anyspeaker.png");
        let uri = glib::filename_to_uri(icon, None).unwrap();
        let output = thumbnail(&uri).unwrap();
        let data = format!("data:image/png;base64,{}", glib::base64_encode(ICON));
        assert_eq!(thumbnail(&data).unwrap(), output);
        let jpeg = glib::base64_decode(&output);
        assert!(jpeg.len() <= MAX_JPEG);
        let cover = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg).unwrap();
        assert!(cover.width().max(cover.height()) <= 384);
        let mut with_trailer = jpeg;
        with_trailer.extend_from_slice(b"private text");
        let data = format!(
            "data:image/jpeg;base64,{}",
            glib::base64_encode(&with_trailer)
        );
        let clean = glib::base64_decode(&thumbnail(&data).unwrap());
        assert!(!clean.windows(12).any(|w| w == b"private text"));
    }

    #[test]
    fn detailed_covers_fit_a_single_thumbnail() {
        let mut state = 3_u32;
        let noisy = image::RgbImage::from_fn(384, 384, |_, _| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let [_, r, g, b] = state.to_le_bytes();
            image::Rgb([r, g, b])
        });
        let mut bytes = Cursor::new(Vec::new());
        noisy.write_to(&mut bytes, ImageFormat::Png).unwrap();
        let jpeg = glib::base64_decode(&encode(bytes.get_ref()).unwrap());
        assert!(jpeg.len() <= MAX_JPEG);
        let cover = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg).unwrap();
        assert!(cover.width() < 384);
        assert_eq!(cover.width(), cover.height());
    }

    #[test]
    fn invisible_colours_cannot_tint_resized_covers() {
        let preview = |hidden| {
            let pixels = image::RgbaImage::from_fn(768, 8, |x, _| {
                if x % 2 == 0 {
                    image::Rgba([128, 128, 128, 255])
                } else {
                    image::Rgba(hidden)
                }
            });
            let mut bytes = Cursor::new(Vec::new());
            pixels.write_to(&mut bytes, ImageFormat::Png).unwrap();
            encode(bytes.get_ref()).unwrap()
        };
        assert!(preview([255, 0, 0, 0]) == preview([0, 0, 255, 0]));
    }

    #[test]
    fn unsupported_and_oversized_artwork_is_ignored() {
        for uri in [
            "file://example.com/cover.jpg",
            "file:///dev/zero",
            "file:///proc/self/status",
            "file:///tmp",
            "file:relative",
            "file:///tmp/\0bad",
            "data:image/png;base64,broken",
            "data:image/svg+xml;base64,PHN2Zy8+",
        ] {
            assert!(thumbnail(uri).is_none());
        }
        assert!(encode(&vec![0; MAX_BYTES + 1]).is_none());
        let mut image = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(4097, 1)
            .write_to(&mut image, ImageFormat::Png)
            .unwrap();
        assert!(encode(image.get_ref()).is_none());
    }
}
