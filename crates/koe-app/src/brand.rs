use std::sync::LazyLock;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

static LOGO: LazyLock<Pixmap> = LazyLock::new(|| {
    Pixmap::decode_png(include_bytes!("../assets/icon-64.png")).expect("decode Koe logo")
});

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrayStatus {
    Idle,
    Recording,
    Busy,
}

fn rgba(pixmap: &Pixmap) -> Vec<u8> {
    pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect()
}

pub fn tray_icon(status: TrayStatus) -> tray_icon::Icon {
    let mut logo = LOGO.clone();
    let color = match status {
        TrayStatus::Idle => None,
        TrayStatus::Recording => Some([255, 67, 87]),
        TrayStatus::Busy => Some([255, 183, 58]),
    };
    if let Some([r, g, b]) = color {
        for (radius, [r, g, b]) in [(10., [20, 20, 31]), (8., [r, g, b])] {
            let badge = PathBuilder::from_circle(51., 51., radius).unwrap();
            let mut paint = Paint::default();
            paint.set_color_rgba8(r, g, b, 255);
            logo.fill_path(
                &badge,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
    tray_icon::Icon::from_rgba(rgba(&logo), logo.width(), logo.height()).expect("Koe tray icon")
}

pub fn window_icon() -> winit::window::Icon {
    winit::window::Icon::from_rgba(rgba(&LOGO), LOGO.width(), LOGO.height())
        .expect("Koe window icon")
}

pub fn settings_texture(ctx: &egui::Context) -> egui::TextureHandle {
    ctx.load_texture(
        "Koe logo",
        egui::ColorImage::from_rgba_premultiplied(
            [LOGO.width() as usize, LOGO.height() as usize],
            LOGO.data(),
        ),
        egui::TextureOptions::LINEAR,
    )
}
