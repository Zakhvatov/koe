//! CPU rasterizer for egui's premultiplied sRGBA meshes.
use anyhow::Result;
use egui::{
    epaint::{ImageData, Primitive, Vertex},
    Color32, TextureId,
};
use std::{collections::HashMap, sync::Arc};
use winit::window::Window;
struct Texture {
    width: usize,
    texels: Vec<Color32>,
}
#[derive(Default)]
pub struct Canvas {
    textures: HashMap<TextureId, Texture>,
}
pub struct Painter {
    canvas: Canvas,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
}
impl Painter {
    pub fn new(window: Arc<Window>) -> Result<Self> {
        let ctx = softbuffer::Context::new(window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        let surface = softbuffer::Surface::new(&ctx, window).map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(Self {
            surface,
            canvas: Canvas::default(),
        })
    }
    pub fn paint(
        &mut self,
        ctx: &egui::Context,
        out: egui::FullOutput,
        window: &Window,
    ) -> Result<()> {
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        self.surface
            .resize(size.width.try_into()?, size.height.try_into()?)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut buf = self
            .surface
            .buffer_mut()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        self.canvas.render(ctx, out, size, &mut buf);
        buf.present().map_err(|e| anyhow::anyhow!("{e}"))
    }
}
impl Canvas {
    pub fn render(
        &mut self,
        ctx: &egui::Context,
        out: egui::FullOutput,
        size: winit::dpi::PhysicalSize<u32>,
        buf: &mut [u32],
    ) {
        for (id, delta) in out.textures_delta.set {
            let width = delta.image.width();
            let texels = match delta.image {
                ImageData::Color(img) => img.pixels.clone(),
                ImageData::Font(img) => img.srgba_pixels(None).collect(),
            };
            if let Some([x, y]) = delta.pos {
                if let Some(t) = self.textures.get_mut(&id) {
                    for (row, data) in texels.chunks(width).enumerate() {
                        let start = (row + y) * t.width + x;
                        t.texels[start..start + width].copy_from_slice(data)
                    }
                }
            } else {
                self.textures.insert(id, Texture { width, texels });
            }
        }

        buf.fill(0);
        let scale = out.pixels_per_point;
        let screen = egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(size.width as f32, size.height as f32),
        );
        for prim in ctx.tessellate(out.shapes, scale) {
            let Primitive::Mesh(mesh) = prim.primitive else {
                continue;
            };
            let Some(t) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let clip = prim.clip_rect * scale;
            for tri in mesh.indices.chunks_exact(3) {
                let v = |i: usize| mesh.vertices[tri[i] as usize];
                let verts = [v(0), v(1), v(2)];
                raster(
                    buf,
                    size.width as usize,
                    screen.intersect(clip),
                    verts,
                    scale,
                    t,
                )
            }
        }
        for id in out.textures_delta.free {
            self.textures.remove(&id);
        }
    }
}
fn raster(
    buf: &mut [u32],
    stride: usize,
    clip: egui::Rect,
    v: [Vertex; 3],
    scale: f32,
    t: &Texture,
) {
    let [a, b, c] = v.map(|p| p.pos * scale);
    let r = egui::Rect::from_min_max(a.min(b).min(c), a.max(b).max(c)).intersect(clip);
    if !r.is_positive() {
        return;
    }
    let ab = b - a;
    let ac = c - a;
    let det = ab.x * ac.y - ab.y * ac.x;
    if det.abs() < 0.00001 {
        return;
    }
    let [ca, cb, cc] = v.map(|p| p.color.to_array().map(f32::from));
    let tw = t.width;
    let th = t.texels.len() / tw;
    let flat = ca == cb && ca == cc;
    // Evaluate shared edges identically in both triangles. Include only top/left ties.
    let edge = |a: egui::Pos2, b: egui::Pos2| {
        let (a, b) = if det > 0. { (a, b) } else { (b, a) };
        let (x, y) = (a.x as f64, a.y as f64);
        let (xx, yy) = (b.x as f64, b.y as f64);
        let inclusive = yy < y || (yy == y && xx > x);
        move |px: f64, py: f64| {
            let d = (y - yy) * px + (xx - x) * py + (x * yy - xx * y);
            if d < 0. || (d == 0. && !inclusive) {
                -1.
            } else {
                (d / det.abs() as f64) as f32
            }
        }
    };
    let (bc, ca_edge, ab_edge) = (edge(b, c), edge(c, a), edge(a, b));
    for y in r.min.y.floor() as usize..r.max.y.ceil() as usize {
        let py = y as f64 + 0.5;
        for x in r.min.x.floor() as usize..r.max.x.ceil() as usize {
            let px = x as f64 + 0.5;
            let (z, u, w) = (bc(px, py), ca_edge(px, py), ab_edge(px, py));
            if u < 0. || w < 0. || z < 0. {
                continue;
            }
            let uv = v[0].uv.to_vec2() * z + v[1].uv.to_vec2() * u + v[2].uv.to_vec2() * w;
            let tex = if uv == egui::Vec2::ZERO {
                t.texels[0].to_array().map(f32::from)
            } else {
                let tx = (uv.x * tw as f32 - 0.5).clamp(0., (tw - 1) as f32);
                let ty = (uv.y * th as f32 - 0.5).clamp(0., (th - 1) as f32);
                let (x0, y0) = (tx as usize, ty as usize);
                let (x1, y1) = ((x0 + 1).min(tw - 1), (y0 + 1).min(th - 1));
                let row = |y: usize, i: usize| {
                    t.texels[y * tw + x0][i] as f32 * (1. - tx.fract())
                        + t.texels[y * tw + x1][i] as f32 * tx.fract()
                };
                std::array::from_fn::<_, 4, _>(|i| {
                    row(y0, i) * (1. - ty.fract()) + row(y1, i) * ty.fract()
                })
            };
            let col = |i: usize| {
                ((if flat {
                    ca[i]
                } else {
                    ca[i] * z + cb[i] * u + cc[i] * w
                }) * tex[i]
                    / 255.)
                    .round() as u32
            };
            let alpha = col(3).min(255);
            let dst = &mut buf[y * stride + x];
            let blend = |i, shift: u32| {
                (col(i) + ((*dst >> shift) & 255) * (255 - alpha) / 255).min(255) << shift
            };
            *dst = blend(0, 16) | blend(1, 8) | blend(2, 0)
        }
    }
}
