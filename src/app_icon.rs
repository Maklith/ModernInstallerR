use std::sync::Arc;

use eframe::egui;
use image::{ImageBuffer, Rgba, imageops};

pub struct AppIcon {
    pub window: Arc<egui::IconData>,
    panel: Option<egui::TextureHandle>,
}

impl AppIcon {
    pub fn new(icon: egui::IconData) -> Self {
        Self {
            window: Arc::new(icon),
            panel: None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        const SIZE: f32 = 96.0;
        // Fit the product artwork without stretching non-square logos.
        let icon = &self.window;
        let size = egui::vec2(icon.width as f32, icon.height as f32);
        let size = size * (SIZE / size.max_elem());
        let pixels = (size * ui.pixels_per_point())
            .round()
            .max(egui::Vec2::splat(1.0));
        let dimensions = [pixels.x as usize, pixels.y as usize];
        if self.panel.as_ref().is_some_and(|t| t.size() != dimensions) {
            self.panel = None;
        }
        let texture = self.panel.get_or_insert_with(|| {
            let source =
                ImageBuffer::<Rgba<u8>, _>::from_raw(icon.width, icon.height, icon.rgba.as_slice())
                    .expect("decoded window icon must be RGBA");
            let scaled = imageops::resize(
                &source,
                pixels.x as u32,
                pixels.y as u32,
                imageops::FilterType::Triangle,
            );
            ui.ctx().load_texture(
                "panel_icon",
                egui::ColorImage::from_rgba_unmultiplied(dimensions, &scaled),
                egui::TextureOptions::LINEAR,
            )
        });
        ui.image((texture.id(), size));
    }
}

#[test]
fn panel_texture_tracks_display_scale_and_reuses_unchanged_sizes() {
    let ctx = egui::Context::default();
    let mut icon = AppIcon::new(egui::IconData {
        width: 2,
        height: 2,
        rgba: vec![255; 16],
    });
    let mut render = |scale, pixels| {
        ctx.set_pixels_per_point(scale);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| icon.show(ui));
        });
        let texture = icon.panel.as_ref().unwrap();
        assert_eq!(texture.size(), [pixels; 2]);
        texture.id()
    };
    let initial = render(1.0, 96);
    assert_eq!(initial, render(1.0, 96));
    assert_ne!(initial, render(1.5, 144));
    render(2.0, 192);
}

#[test]
fn non_square_product_logo_keeps_its_aspect_ratio() {
    let ctx = egui::Context::default();
    let mut logo = AppIcon::new(egui::IconData {
        width: 4,
        height: 3,
        rgba: vec![255; 48],
    });
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| logo.show(ui));
    });
    assert_eq!(logo.panel.unwrap().size(), [96, 72]);
}
