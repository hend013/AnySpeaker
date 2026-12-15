use crate::{
    palette::Palette,
    player::{HEADER_DARK, HEADER_LIGHT, ICON},
    Result,
};
use gtk::gdk_pixbuf::Pixbuf;
use gtk::prelude::*;
use std::{cell::Cell, path::Path, rc::Rc};

fn load(mut data: &[u8]) -> Result<cairo::ImageSurface> {
    cairo::ImageSurface::create_from_png(&mut data).map_err(|e| e.to_string())
}

fn paint(cr: &cairo::Context, image: &cairo::ImageSurface, size: i32) -> Result<()> {
    cr.scale(
        size as f64 / image.width() as f64,
        size as f64 / image.height() as f64,
    );
    cr.set_source_surface(image, 0., 0.)
        .map_err(|e| e.to_string())?;
    cr.source().set_filter(cairo::Filter::Best);
    cr.paint().map_err(|e| e.to_string())
}

pub fn transparent_logo(theme: Rc<Cell<Palette>>, size: i32) -> Result<gtk::DrawingArea> {
    let dark = load(HEADER_DARK)?;
    let light = load(HEADER_LIGHT)?;
    let logo = gtk::DrawingArea::new();
    logo.set_size_request(size, size);
    logo.set_halign(gtk::Align::Center);
    logo.set_valign(gtk::Align::Center);
    logo.connect_draw(move |area, cr| {
        let image = if theme.get().dark { &dark } else { &light };
        let _ = paint(cr, image, area.allocated_width());
        glib::Propagation::Proceed
    });
    Ok(logo)
}

fn surface(size: i32) -> Result<cairo::ImageSurface> {
    let scaled = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size)
        .map_err(|e| e.to_string())?;
    let context = cairo::Context::new(&scaled).map_err(|e| e.to_string())?;
    paint(&context, &load(ICON)?, size)?;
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
}

#[test]
fn transparent_header_logos() {
    for png in [HEADER_DARK, HEADER_LIGHT] {
        let logo = image::load_from_memory(png).unwrap().into_rgba8();
        assert_eq!(logo.dimensions(), (80, 80));
        assert_eq!(logo.get_pixel(0, 0)[3], 0);
        assert_eq!(logo.get_pixel(40, 30)[3], 0);
        assert!(logo.pixels().any(|p| p[3] == 255));
    }
}
