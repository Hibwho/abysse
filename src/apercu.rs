//! Colonne d'aperçu : image, code coloré, miniature Windows (PDF, vidéo, Office…), résumé d'un dossier.

use crate::fsmodel::{self, Entree, Famille};
use crate::i18n::{tr, trf};
use crate::shell::{ImageRgba, Vignettes};
use eframe::egui::{self, RichText, TextureHandle};
use std::path::{Path, PathBuf};

const IMAGES: [&str; 7] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "ico"];
const MAX_TEXTE: usize = 128 * 1024;
const MAX_LIGNES: usize = 400;

enum Contenu {
    Rien,
    Image(String),
    Texte { code: String, langue: String, tronque: bool },
    Vignette,
    Dossier { dossiers: usize, fichiers: usize, premiers: Vec<String> },
}

pub struct Apercu {
    chemin: Option<PathBuf>,
    contenu: Contenu,
    vignette: Option<TextureHandle>,
    attente: bool,
}

impl Apercu {
    pub fn new() -> Self {
        Apercu { chemin: None, contenu: Contenu::Rien, vignette: None, attente: false }
    }

    /// À appeler à chaque image : ne recalcule que si l'élément visé a changé.
    pub fn maj(&mut self, e: Option<&Entree>, vignettes: &Vignettes) {
        if e.map(|e| &e.chemin) == self.chemin.as_ref() {
            return;
        }
        self.chemin = e.map(|e| e.chemin.clone());
        self.vignette = None;
        self.attente = false;
        self.contenu = match e {
            None => Contenu::Rien,
            Some(e) if e.dossier => resume_dossier(&e.chemin),
            Some(e) if IMAGES.contains(&e.ext.as_str()) => Contenu::Image(format!("file://{}", e.chemin.display())),
            Some(e) => match lire_texte(e) {
                Some((code, tronque)) => Contenu::Texte { code, langue: e.ext.clone(), tronque },
                None => {
                    vignettes.demander(&e.chemin, 1024);
                    self.attente = true;
                    Contenu::Vignette
                }
            },
        };
    }

    pub fn recevoir(&mut self, ctx: &egui::Context, p: &Path, img: Option<ImageRgba>) {
        if self.chemin.as_deref() != Some(p) {
            return;
        }
        self.attente = false;
        self.vignette = img.map(|i| {
            ctx.load_texture(
                format!("vignette:{}", p.display()),
                egui::ColorImage::from_rgba_unmultiplied([i.l, i.h], &i.px),
                egui::TextureOptions::LINEAR,
            )
        });
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, e: Option<&Entree>) {
        let Some(e) = e else {
            ui.weak(tr("Aucun élément sous le curseur."));
            return;
        };
        ui.add(egui::Label::new(RichText::new(&e.nom).size(17.0).strong()).wrap());
        ui.add_space(4.0);
        egui::Grid::new("infos_apercu").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            ui.weak(tr("Type"));
            ui.label(if e.dossier { tr("Dossier") } else { format!("{} · .{}", e.famille.nom_affiche(), e.ext) });
            ui.end_row();
            if !e.dossier {
                ui.weak(tr("Taille"));
                ui.label(fsmodel::taille_txt(e.taille));
                ui.end_row();
            }
            ui.weak(tr("Modifié"));
            ui.horizontal(|ui| {
                ui.label(fsmodel::date_txt(e.modif));
                ui.label(RichText::new(fsmodel::age_txt(e.modif)).color(fsmodel::couleur_age(e.modif)).monospace().strong());
            });
            ui.end_row();
        });
        ui.separator();

        let largeur = ui.available_width();
        match &self.contenu {
            Contenu::Rien => {}
            Contenu::Image(uri) => {
                ui.add(egui::Image::new(uri.as_str()).max_width(largeur).max_height(420.0).maintain_aspect_ratio(true));
            }
            Contenu::Texte { code, langue, tronque } => {
                egui::ScrollArea::both().id_salt("apercu_texte").auto_shrink([false, false]).show(ui, |ui| {
                    let theme = egui_extras::syntax_highlighting::CodeTheme::from_memory(ui.ctx(), ui.style());
                    egui_extras::syntax_highlighting::code_view_ui(ui, &theme, code, langue);
                    if *tronque {
                        ui.weak(trf("… aperçu limité aux {n} premières lignes", &[("n", &MAX_LIGNES)]));
                    }
                });
            }
            Contenu::Vignette => match &self.vignette {
                Some(t) => {
                    let s = t.size_vec2();
                    let f = (largeur / s.x).min(420.0 / s.y).min(1.5);
                    ui.image(egui::load::SizedTexture::new(t.id(), s * f));
                }
                None if self.attente => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(tr("Miniature demandée à Windows…"));
                    });
                }
                None => {
                    ui.label(RichText::new(e.ext.to_uppercase()).size(40.0).color(e.famille.couleur()).strong());
                    ui.weak(tr("Pas d'aperçu disponible pour ce type de fichier."));
                }
            },
            Contenu::Dossier { dossiers, fichiers, premiers } => {
                ui.label(trf("{dossiers} dossier(s) · {fichiers} fichier(s)", &[("dossiers", dossiers), ("fichiers", fichiers)]));
                ui.add_space(4.0);
                for n in premiers {
                    ui.label(RichText::new(n).color(crate::theme::pal().texte_doux));
                }
                if dossiers + fichiers > premiers.len() {
                    ui.weak("…");
                }
            }
        }
    }
}

fn resume_dossier(p: &Path) -> Contenu {
    match fsmodel::lire_dossier(p) {
        Ok(v) => {
            let dossiers = v.iter().filter(|e| e.dossier).count();
            let premiers = v.iter().filter(|e| !e.cache).take(25).map(|e| if e.dossier { format!("{}\\", e.nom) } else { e.nom.clone() }).collect();
            Contenu::Dossier { dossiers, fichiers: v.len() - dossiers, premiers }
        }
        Err(_) => Contenu::Dossier { dossiers: 0, fichiers: 0, premiers: vec![tr("(lecture impossible)")] },
    }
}

/// Lit le début d'un fichier s'il ressemble à du texte (pas d'octet nul, UTF-8 valide).
fn lire_texte(e: &Entree) -> Option<(String, bool)> {
    let probable = matches!(e.famille, Famille::Code | Famille::Texte | Famille::Donnees) || e.ext.is_empty() || e.taille < 64 * 1024;
    if !probable || matches!(e.famille, Famille::Image | Famille::Video | Famille::Audio | Famille::Pdf | Famille::Office | Famille::Archive | Famille::Programme | Famille::Police) {
        return None;
    }
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(&e.chemin).ok()?.take(MAX_TEXTE as u64).read_to_end(&mut buf).ok()?;
    if buf.iter().take(8192).any(|&b| b == 0) {
        return None;
    }
    let texte = String::from_utf8_lossy(&buf);
    let mut lignes = texte.lines();
    let code: Vec<&str> = lignes.by_ref().take(MAX_LIGNES).collect();
    let tronque = lignes.next().is_some() || buf.len() == MAX_TEXTE;
    Some((code.join("\n"), tronque))
}
