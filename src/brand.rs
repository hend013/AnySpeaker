use crate::Result;
use gtk::gdk_pixbuf::Pixbuf;
use std::path::Path;

const ORIGINAL: &[u8] = include_bytes!("../assets/anyspeaker.png");
pub const URL: &str = "/anyspeaker.png";

fn surface(size: i32) -> Result<cairo::ImageSurface> {
    let original =
        cairo::ImageSurface::create_from_png(&mut &ORIGINAL[..]).map_err(|e| e.to_string())?;
    let scaled = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size)
        .map_err(|e| e.to_string())?;
    let context = cairo::Context::new(&scaled).map_err(|e| e.to_string())?;
    context.scale(
        size as f64 / original.width() as f64,
        size as f64 / original.height() as f64,
    );
    context
        .set_source_surface(&original, 0., 0.)
        .map_err(|e| e.to_string())?;
    context.source().set_filter(cairo::Filter::Best);
    context.paint().map_err(|e| e.to_string())?;
    Ok(scaled)
}

pub fn icon(size: i32) -> Result<Pixbuf> {
    gtk::gdk::pixbuf_get_from_surface(surface(size)?.as_ref(), 0, 0, size, size)
        .ok_or("Could not render icon".into())
}

pub fn png(size: i32) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    surface(size)?
        .write_to_png(&mut data)
        .map_err(|e| e.to_string())?;
    Ok(data)
}

pub fn install(dir: &Path) -> Result<()> {
    for size in [16, 24, 32, 48, 64, 96, 128, 256, 512] {
        let folder = dir.join(format!("{size}x{size}/apps"));
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        std::fs::write(folder.join("anyspeaker.png"), png(size)?).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[test]
fn shared_icon() {
    let bytes = png(180).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(surface(36).unwrap().height(), 36);
    assert_eq!(crate::PAGE.matches(URL).count(), 2);
    assert!(crate::PAGE.contains(&format!("<h1>{}</h1>", crate::TITLE)));
    assert!(crate::PAGE.contains(&format!("<title>{}</title>", crate::TITLE)));
    assert!(crate::PAGE.contains(&format!("'{}'", crate::WS_PROTOCOL)));
}
