// En version optimisée, pas de console noire derrière la fenêtre.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod annuler;
mod apercu;
mod app;
mod config;
mod editeur;
mod fsmodel;
mod i18n;
mod ops;
mod panneau;
mod presse;
mod recherche;
mod reglages_ui;
mod shell;
mod theme;
mod visionneuse;
mod zoom;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Abysse")
            .with_inner_size([1500.0, 900.0])
            .with_min_inner_size([760.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native("Abysse", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
