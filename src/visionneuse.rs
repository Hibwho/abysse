//! Visionneuse PDF intégrée : pages en défilement continu, zoom, aller à une page.
//! Les pages sont dessinées par le moteur PDF de Windows, seulement celles qui sont visibles,
//! à la résolution qu'il faut pour l'écran.

use crate::i18n::{tr, trf};
use crate::shell::Vignettes;
use eframe::egui::{self, pos2, vec2, Color32, Rect, RichText, Sense, TextureHandle};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const ECART: f32 = 12.0;
const PALIERS: [i32; 4] = [512, 1024, 2048, 3072];

pub struct Visionneuse {
    pub chemin: PathBuf,
    vignettes: Vignettes,
    /// Nombre de pages (0 tant que la première page n'est pas arrivée).
    pages: u32,
    /// Hauteur / largeur d'une page (d'après la première).
    format: f32,
    /// Zoom relatif à « pleine largeur » (1,0).
    zoom: f32,
    textures: HashMap<u32, (i32, TextureHandle)>,
    demandes: HashSet<(u32, i32)>,
    echecs: HashSet<u32>,
    page_courante: u32,
    saisie_page: String,
    aller_a: Option<u32>,
}

impl Visionneuse {
    pub fn new(chemin: &Path, ctx: &egui::Context) -> Self {
        let v = Visionneuse {
            chemin: chemin.to_path_buf(),
            vignettes: Vignettes::new(ctx.clone()),
            pages: 0,
            format: 1.414,
            zoom: 1.0,
            textures: HashMap::new(),
            demandes: HashSet::new(),
            echecs: HashSet::new(),
            page_courante: 0,
            saisie_page: "1".into(),
            aller_a: None,
        };
        v.vignettes.demander_page(chemin, 0, 1024);
        v
    }

    fn recevoir(&mut self, ctx: &egui::Context) {
        for (_, page, niveau, img) in self.vignettes.recues() {
            match img {
                Some(i) => {
                    if i.pages > 0 {
                        self.pages = i.pages;
                    }
                    if page == 0 && i.l > 0 {
                        self.format = i.h as f32 / i.l as f32;
                    }
                    let garder = self.textures.get(&page).is_none_or(|(n, _)| niveau > *n);
                    if garder {
                        let t = ctx.load_texture(
                            format!("pdf:{}:{page}:{niveau}", self.chemin.display()),
                            egui::ColorImage::from_rgba_unmultiplied([i.l, i.h], &i.px),
                            egui::TextureOptions::LINEAR,
                        );
                        self.textures.insert(page, (niveau, t));
                    }
                }
                None => {
                    self.echecs.insert(page);
                }
            }
        }
    }

    pub fn titre(&self) -> String {
        crate::fsmodel::nom_court(&self.chemin)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        self.recevoir(&ui.ctx().clone());
        self.barre(ui);
        ui.separator();
        if self.pages == 0 {
            if self.echecs.contains(&0) {
                ui.label(tr("Impossible de lire ce PDF (protégé par mot de passe ou abîmé). Ouvre-le avec l'appli Windows."));
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Ouverture du PDF…"));
                });
            }
            return;
        }
        self.pages_ui(ui);
    }

    fn barre(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("−").on_hover_text(tr("Dézoomer (Ctrl+molette)")).clicked() {
                self.zoom = (self.zoom / 1.2).max(0.2);
            }
            ui.label(RichText::new(format!("{:.0} %", self.zoom * 100.0)).monospace());
            if ui.button("+").on_hover_text(tr("Zoomer (Ctrl+molette)")).clicked() {
                self.zoom = (self.zoom * 1.2).min(6.0);
            }
            if ui.button(tr("Pleine largeur")).clicked() {
                self.zoom = 1.0;
            }
            ui.separator();
            if self.pages > 0 {
                if ui.small_button("⏶").on_hover_text(tr("Page précédente")).clicked() {
                    self.aller_a = Some(self.page_courante.saturating_sub(1));
                }
                if ui.small_button("⏷").on_hover_text(tr("Page suivante")).clicked() {
                    self.aller_a = Some((self.page_courante + 1).min(self.pages - 1));
                }
                let r = ui.add(egui::TextEdit::singleline(&mut self.saisie_page).desired_width(36.0).horizontal_align(egui::Align::Center));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Ok(n) = self.saisie_page.trim().parse::<u32>() {
                        self.aller_a = Some(n.clamp(1, self.pages) - 1);
                    }
                }
                ui.label(trf("/ {pages}", &[("pages", &self.pages)]));
            }
            ui.separator();
            if ui.button(tr("Ouvrir avec l'appli Windows")).clicked() {
                let _ = crate::shell::ouvrir(&self.chemin);
            }
        });
    }

    fn pages_ui(&mut self, ui: &mut egui::Ui) {
        // Ctrl+molette (ou pincement) : zoom de la visionneuse.
        if ui.rect_contains_pointer(ui.max_rect()) {
            let z = ui.input(|i| i.zoom_delta());
            if (z - 1.0).abs() > 1e-4 {
                self.zoom = (self.zoom * z).clamp(0.2, 6.0);
            }
        }
        let dispo = (ui.available_width() - 16.0).max(120.0);
        let largeur = dispo * self.zoom;
        let hauteur = largeur * self.format;
        let pas = hauteur + ECART;
        let total = vec2(largeur.max(dispo), self.pages as f32 * pas);
        let mut defil = egui::ScrollArea::both().auto_shrink([false, false]);
        if let Some(p) = self.aller_a.take() {
            defil = defil.vertical_scroll_offset(p as f32 * pas);
        }
        let ppp = ui.ctx().pixels_per_point();
        defil.show_viewport(ui, |ui, vue| {
            let (cadre, _) = ui.allocate_exact_size(total, Sense::hover());
            let x0 = cadre.left() + (total.x - largeur) / 2.0;
            let premiere = (vue.min.y / pas).floor().max(0.0) as u32;
            let derniere = ((vue.max.y / pas).ceil() as u32).min(self.pages.saturating_sub(1));
            let centre = ((vue.center().y / pas).floor().max(0.0) as u32).min(self.pages.saturating_sub(1));
            if centre != self.page_courante {
                self.page_courante = centre;
                self.saisie_page = (centre + 1).to_string();
            }
            let besoin = PALIERS.into_iter().find(|&n| n as f32 >= largeur * ppp).unwrap_or(3072);
            let peintre = ui.painter();
            for i in premiere..=derniere {
                let r = Rect::from_min_size(pos2(x0, cadre.top() + i as f32 * pas), vec2(largeur, hauteur));
                peintre.rect_filled(r, 2.0, Color32::WHITE);
                match self.textures.get(&i) {
                    Some((niveau, t)) => {
                        peintre.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        if *niveau < besoin && self.demandes.insert((i, besoin)) {
                            self.vignettes.demander_page(&self.chemin, i, besoin);
                        }
                    }
                    None => {
                        if self.echecs.contains(&i) {
                            peintre.text(r.center(), egui::Align2::CENTER_CENTER, tr("Page illisible"), egui::FontId::proportional(14.0), Color32::GRAY);
                        } else if self.demandes.insert((i, besoin)) {
                            self.vignettes.demander_page(&self.chemin, i, besoin);
                        }
                    }
                }
            }
            // On libère les pages loin de l'écran pour ne pas garder tout le PDF en mémoire.
            let garde = premiere.saturating_sub(6)..=derniere + 6;
            self.textures.retain(|p, _| garde.contains(p));
            self.demandes.retain(|(p, _)| garde.contains(p));
        });
    }
}
