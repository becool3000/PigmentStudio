//! Inspect a frozen preview. Only GPU copy submission and thumbnail upload run on the UI thread.
use crate::{
    gpu::{self, CanvasDims, PaintGpu},
    serve::vision::{filter, View},
};
use std::sync::mpsc::Receiver;

#[derive(Default)]
pub struct Panel {
    pub open: bool,
    pub rect: Option<egui::Rect>,
    view: View,
    texture: Option<egui::TextureHandle>,
    job: Option<Receiver<Result<egui::ColorImage, String>>>,
    error: Option<String>,
}
impl Panel {
    pub fn show(&mut self, ctx: &egui::Context) -> bool {
        if !self.open {
            self.rect = None;
            self.texture = None;
            return false;
        }
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(Ok(image)) => {
                    self.texture =
                        Some(ctx.load_texture("Studio inspection", image, Default::default()));
                    self.job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(40))
                }
                _ => {
                    self.error = Some("Could not inspect this snapshot.".into());
                    self.job = None;
                }
            }
        }
        let mut refresh = self.texture.is_none() && self.error.is_none();
        self.rect = egui::Window::new("Studio Inspection")
            .open(&mut self.open)
            .default_width(460.)
            .show(ctx, |ui| {
                ui.add_enabled_ui(self.job.is_none(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (v, label) in [
                            (View::Color, "Color"),
                            (View::Grayscale, "Values"),
                            (View::Notan, "Notan"),
                            (View::Blurred, "Blur"),
                            (View::Edges, "Edges"),
                            (View::Mirrored, "Mirror"),
                            (View::Saturation, "Saturation"),
                            (View::Temperature, "Warm / cool"),
                        ] {
                            refresh |= ui.selectable_value(&mut self.view, v, label).changed();
                        }
                    });
                    refresh |= ui.button("Refresh snapshot").clicked();
                });
                if let Some(message) = &self.error {
                    ui.label(message);
                }
                if let Some(tex) = &self.texture {
                    ui.image((
                        tex.id(),
                        tex.size_vec2() * (ui.available_width() / tex.size_vec2().x).min(1.),
                    ));
                }
                if self.job.is_some() {
                    ui.spinner();
                }
            })
            .map(|w| w.response.rect);
        refresh && self.job.is_none() && self.open
    }
    pub fn snapshot(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, paint: &PaintGpu) {
        let mut encoder = device.create_command_encoder(&Default::default());
        let buf = paint.readback(device, &mut encoder);
        queue.submit([encoder.finish()]);
        let rx = PaintGpu::map_bytes_async(buf);
        let (tx, job) = std::sync::mpsc::channel();
        self.job = Some(job);
        self.error = None;
        let dims = paint.dims;
        let view = self.view;
        std::thread::spawn(move || {
            let build = || -> Result<_, String> {
                let data = rx.recv().map_err(|e| e.to_string())??;
                let small: CanvasDims = gpu::fit_within(dims, Some(800));
                let px = gpu::unpad_rgba(&data, dims);
                let px = gpu::downsample_rgba(&px, dims, small);
                let out = filter(px, small, view, None)?;
                Ok(egui::ColorImage::from_rgba_unmultiplied(
                    [small.width as usize, small.height as usize],
                    &out,
                ))
            };
            let _ = tx.send(build());
        });
    }
}
