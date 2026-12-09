//! Éditeur de texte intégré : une fenêtre par fichier, coloration du code, Ctrl+S pour enregistrer.

use crate::i18n::{tr, trf};
use eframe::egui::{self, Key, Modifiers, RichText};
use std::path::{Path, PathBuf};

const TAILLE_MAX: u64 = 4 * 1024 * 1024;

pub struct Editeur {
    pub chemin: PathBuf,
    texte: String,
    original: String,
    langue: String,
    ouvert: bool,
    /// L'utilisateur a voulu fermer alors qu'il reste des modifications : on lui demande quoi faire.
    fermeture_demandee: bool,
    message: Option<String>,
}

impl Editeur {
    pub fn ouvrir(chemin: &Path) -> Result<Self, String> {
        let taille = std::fs::metadata(chemin).map_err(|e| e.to_string())?.len();
        if taille > TAILLE_MAX {
            return Err(trf("Fichier trop gros pour l'éditeur intégré ({n} Mo, maximum 4).", &[("n", &(taille / (1024 * 1024)))]));
        }
        let octets = std::fs::read(chemin).map_err(|e| e.to_string())?;
        let texte = String::from_utf8(octets).map_err(|_| tr("Ce fichier n'est pas du texte UTF-8 : ouvre-le avec une autre appli."))?;
        Ok(Editeur {
            chemin: chemin.to_path_buf(),
            langue: chemin.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default(),
            original: texte.clone(),
            texte,
            ouvert: true,
            fermeture_demandee: false,
            message: None,
        })
    }

    pub fn modifie(&self) -> bool {
        self.texte != self.original
    }

    /// Faux quand la fenêtre a été fermée (et qu'il ne reste rien à enregistrer).
    pub fn ouvert(&self) -> bool {
        self.ouvert
    }

    fn enregistrer(&mut self) {
        match std::fs::write(&self.chemin, &self.texte) {
            Ok(()) => {
                self.original = self.texte.clone();
                self.message = Some(trf("Enregistré à {heure}", &[("heure", &chrono::Local::now().format("%H:%M:%S"))]));
            }
            Err(e) => self.message = Some(trf("Enregistrement impossible : {erreur}", &[("erreur", &e)])),
        }
    }

    pub fn titre(&self) -> String {
        format!("{}{}", if self.modifie() { "● " } else { "" }, crate::fsmodel::nom_court(&self.chemin))
    }

    /// Fermer l'onglet : vrai si on peut fermer tout de suite ; sinon la question s'affiche dans l'onglet.
    pub fn demander_fermeture(&mut self) -> bool {
        if self.modifie() {
            self.fermeture_demandee = true;
            false
        } else {
            true
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.add_enabled(self.modifie(), egui::Button::new(tr("Enregistrer (Ctrl+S)"))).clicked() {
                self.enregistrer();
            }
            if ui.add_enabled(self.modifie(), egui::Button::new(tr("Annuler les modifications"))).clicked() {
                self.texte = self.original.clone();
            }
            ui.label(RichText::new(self.chemin.display().to_string()).weak().small());
        });
        if self.fermeture_demandee {
            ui.horizontal(|ui| {
                ui.colored_label(crate::theme::pal().accent, tr("Modifications non enregistrées."));
                if ui.button(tr("Enregistrer et fermer")).clicked() {
                    self.enregistrer();
                    if !self.modifie() {
                        self.ouvert = false;
                    }
                }
                if ui.button(tr("Fermer sans enregistrer")).clicked() {
                    self.ouvert = false;
                }
                if ui.button(tr("Continuer")).clicked() {
                    self.fermeture_demandee = false;
                }
            });
        }
        if let Some(m) = &self.message {
            ui.label(RichText::new(m).small());
        }
        ui.separator();
        let theme = egui_extras::syntax_highlighting::CodeTheme::from_memory(ui.ctx(), ui.style());
        let langue = self.langue.clone();
        let mut mise_en_forme = |ui: &egui::Ui, texte: &str, largeur: f32| {
            let mut job = egui_extras::syntax_highlighting::highlight(ui.ctx(), ui.style(), &theme, texte, &langue);
            job.wrap.max_width = largeur;
            ui.fonts(|f| f.layout_job(job))
        };
        let reponse = egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.texte)
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(40)
                        .layouter(&mut mise_en_forme),
                )
            })
            .inner;
        if reponse.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
            self.enregistrer();
        }
    }
}
