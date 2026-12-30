use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Color32, RichText};
use qrcode::{Color, QrCode};

use super::{ACCENT, BORDER, INFO, Input, SURFACE, hinted_button};
use crate::library::Library;
use crate::phone_remote::PhoneRemote;
use crate::player::Player;

#[derive(Default)]
pub(super) struct RemotePanel {
    pub(super) open: bool,
    library: Arc<OnceLock<Arc<Library>>>,
    server: Option<PhoneRemote>,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
}

impl RemotePanel {
    pub(super) fn set_library(&self, library: Arc<Library>) {
        let _ = self.library.set(library);
    }

    pub(super) fn active(&self) -> bool {
        self.server.is_some()
    }

    pub(super) fn toggle(&mut self, player: &Player) {
        self.open = !self.open;
        if self.open && !self.active() {
            self.start(player);
        }
    }

    pub(super) fn input(&mut self, input: Input, player: &Player) {
        match input {
            Input::Back => self.open = false,
            Input::Queue if self.active() => self.stop(),
            Input::Open if !self.active() => self.start(player),
            _ => {}
        }
    }

    fn start(&mut self, player: &Player) {
        self.error = None;
        match PhoneRemote::start(player.clone(), Arc::clone(&self.library)) {
            Ok(server) => self.server = Some(server),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn stop(&mut self) {
        self.server = None;
        self.texture = None;
    }

    pub(super) fn show(&mut self, context: &egui::Context, player: &Player) {
        if !self.open {
            return;
        }
        if let Some(server) = &self.server {
            self.texture
                .get_or_insert_with(|| qr_texture(context, &server.qr));
        }
        let dialog = egui::Modal::new(egui::Id::new("phone-remote"))
            .frame(
                egui::Frame::popup(&context.style())
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0_f32, BORDER))
                    .inner_margin(20),
            )
            .show(context, |ui| {
                ui.set_width(300.0);
                ui.vertical_centered(|ui| {
                    ui.heading("Phone remote");
                    ui.add_space(8.0);
                    if let Some(texture) = &self.texture {
                        ui.label("Connect your phone to the same Wi-Fi and scan with its camera.");
                        ui.add_space(12.0);
                        ui.add(
                            egui::Image::from_texture(texture)
                                .fit_to_exact_size(texture.size_vec2() * 4.0)
                                .alt_text("Scan to open the Deckzoid phone remote"),
                        );
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("The remote stays on when you close this.").color(INFO),
                        );
                    } else if let Some(error) = &self.error {
                        ui.label(RichText::new("Could not start the phone remote").color(ACCENT));
                        ui.label(error);
                    } else {
                        ui.label("Phone remote is off.");
                    }
                    ui.add_space(12.0);
                    ui.columns(2, |columns| {
                        columns[0].vertical_centered(|ui| {
                            if self.active() {
                                if ui.add(hinted_button("Y", "Turn off remote")).clicked() {
                                    self.stop();
                                }
                            } else {
                                let action = if self.error.is_some() {
                                    "Try again"
                                } else {
                                    "Turn on remote"
                                };
                                if ui.add(hinted_button("A", action)).clicked() {
                                    self.start(player);
                                }
                            }
                        });
                        columns[1].vertical_centered(|ui| {
                            if ui.add(hinted_button("B", "Close")).clicked() {
                                self.open = false;
                            }
                        });
                    });
                });
            });
        if dialog.should_close() {
            self.open = false;
        }
    }
}

fn qr_texture(context: &egui::Context, qr: &QrCode) -> egui::TextureHandle {
    const QUIET_ZONE: usize = 4;
    let size = qr.width() + QUIET_ZONE * 2;
    let mut image = egui::ColorImage::filled([size, size], Color32::WHITE);
    for (row, modules) in qr.to_colors().chunks_exact(qr.width()).enumerate() {
        for (column, color) in modules.iter().enumerate() {
            if *color == Color::Dark {
                image[(column + QUIET_ZONE, row + QUIET_ZONE)] = Color32::BLACK;
            }
        }
    }
    context.load_texture("phone remote QR", image, egui::TextureOptions::NEAREST)
}
