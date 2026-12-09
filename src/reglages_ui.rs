//! Écran Réglages : tout ce que contient config.toml, modifiable dans l'appli et appliqué en direct.

use crate::config::{self, Action, Appli, Config, Favori, Palier, Regle};
use crate::fsmodel::Famille;
use crate::i18n::{tr, trf};
use crate::theme;
use eframe::egui::{self, Color32, RichText};
use std::path::PathBuf;

pub enum Sortie {
    Rien,
    Enregistrer,
    Recharger,
    OuvrirFichier,
}

/// Affiche les réglages. `modifie` : des changements ne sont pas encore enregistrés.
pub fn ui(ui: &mut egui::Ui, c: &mut Config, modifie: bool) -> Sortie {
    let mut sortie = Sortie::Rien;
    ui.horizontal(|ui| {
        ui.heading(tr("Réglages"));
        ui.add_space(12.0);
        if ui.add_enabled(modifie, egui::Button::new(tr("Enregistrer"))).clicked() {
            sortie = Sortie::Enregistrer;
        }
        if ui.add_enabled(modifie, egui::Button::new(tr("Annuler les modifications"))).clicked() {
            sortie = Sortie::Recharger;
        }
        if ui.button(tr("Ouvrir config.toml")).on_hover_text(config::Config::chemin().display().to_string()).clicked() {
            sortie = Sortie::OuvrirFichier;
        }
        if modifie {
            ui.colored_label(theme::pal().accent, tr("● modifications non enregistrées (déjà appliquées à l'écran)"));
        }
    });
    ui.separator();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width(900.0);
        general(ui, c);
        types(ui, c);
        age(ui, c);
        zoom(ui, c);
        recherche(ui, c);
        favoris(ui, c);
        applis(ui, c);
        regles(ui, c);
        actions(ui, c);
    });
    sortie
}

fn section(ui: &mut egui::Ui, titre: &str, ouvert: bool, contenu: impl FnOnce(&mut egui::Ui)) {
    egui::CollapsingHeader::new(RichText::new(titre).strong().size(15.0)).default_open(ouvert).show(ui, |ui| {
        contenu(ui);
        ui.add_space(6.0);
    });
}

fn couleur(ui: &mut egui::Ui, hex: &mut String) -> bool {
    let mut c = theme::depuis_hex(hex).unwrap_or(Color32::GRAY);
    let r = egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque);
    if r.changed() {
        *hex = theme::vers_hex(c);
        true
    } else {
        false
    }
}

/// Une liste éditée comme du texte (« a, b, c »). Le texte en cours de saisie est gardé tant que le champ a le focus.
fn liste(ui: &mut egui::Ui, id: impl std::hash::Hash, v: &mut Vec<String>, sep: char, largeur: f32) {
    let id = ui.id().with(id);
    let joint = v.join(&format!("{sep} "));
    let mut t = ui.data(|d| d.get_temp::<String>(id)).unwrap_or(joint);
    let r = ui.add(egui::TextEdit::singleline(&mut t).desired_width(largeur));
    if r.changed() {
        *v = t.split(sep).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    }
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, t));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
}

/// Des arguments de ligne de commande édités comme du texte : espaces pour séparer, guillemets pour grouper.
fn arguments(ui: &mut egui::Ui, id: impl std::hash::Hash, v: &mut Vec<String>) {
    let id = ui.id().with(id);
    let joint = v.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect::<Vec<_>>().join(" ");
    let mut t = ui.data(|d| d.get_temp::<String>(id)).unwrap_or(joint);
    let r = ui.add(egui::TextEdit::singleline(&mut t).desired_width(260.0).hint_text("{chemin}"));
    if r.changed() {
        *v = decouper_arguments(&t);
    }
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, t));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
}

pub fn decouper_arguments(t: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut courant = String::new();
    let mut guillemets = false;
    for ch in t.chars() {
        match ch {
            '"' => guillemets = !guillemets,
            ' ' if !guillemets => {
                if !courant.is_empty() {
                    v.push(std::mem::take(&mut courant));
                }
            }
            _ => courant.push(ch),
        }
    }
    if !courant.is_empty() {
        v.push(courant);
    }
    v
}

fn chemin(ui: &mut egui::Ui, p: &mut PathBuf, largeur: f32) {
    let mut t = p.display().to_string();
    if ui.add(egui::TextEdit::singleline(&mut t).desired_width(largeur)).changed() {
        *p = PathBuf::from(t);
    }
}

fn supprimer(ui: &mut egui::Ui) -> bool {
    ui.small_button("✕").on_hover_text(tr("Supprimer")).clicked()
}

fn general(ui: &mut egui::Ui, c: &mut Config) {
    let r = &mut c.reglages;
    section(ui, &tr("Général et apparence"), true, |ui| {
        egui::Grid::new("general").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label(tr("Langue"));
            let langues = crate::i18n::langues_disponibles();
            let actuelle = langues.iter().find(|(code, _)| *code == r.langue).map(|(_, n)| n.clone()).unwrap_or(r.langue.clone());
            egui::ComboBox::from_id_salt("langue").selected_text(actuelle).show_ui(ui, |ui| {
                for (code, nom) in langues {
                    ui.selectable_value(&mut r.langue, code, nom);
                }
            });
            ui.end_row();

            ui.label(tr("Thème"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut r.theme, "sombre".to_string(), tr("Sombre"));
                ui.selectable_value(&mut r.theme, "clair".to_string(), tr("Clair"));
            });
            ui.end_row();

            ui.label(tr("Couleur d'accent"));
            ui.horizontal(|ui| {
                couleur(ui, &mut r.accent);
                if ui.small_button(tr("par défaut")).clicked() {
                    r.accent = "#f0b84a".into();
                }
            });
            ui.end_row();

            ui.label(tr("Taille de l'interface"));
            ui.add(egui::Slider::new(&mut r.taille_interface, 0.7..=2.0).step_by(0.05).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)));
            ui.end_row();

            ui.label(tr("Dossiers au premier lancement"));
            ui.vertical(|ui| {
                while r.dossiers_depart.len() < 2 {
                    r.dossiers_depart.push(PathBuf::new());
                }
                for (i, p) in r.dossiers_depart.iter_mut().enumerate().take(2) {
                    ui.horizontal(|ui| {
                        ui.label(if i == 0 { tr("gauche") } else { tr("droite") });
                        chemin(ui, p, 360.0);
                    });
                }
                ui.label(RichText::new(tr("Vide : dossier personnel et téléchargements.")).weak().small());
            });
            ui.end_row();
        });
    });
}

fn types(ui: &mut egui::Ui, c: &mut Config) {
    let r = &mut c.reglages;
    section(ui, &tr("Types de fichiers"), false, |ui| {
        ui.label(RichText::new(tr("Couleur de chaque type, et extensions supplémentaires à y ranger (séparées par des virgules).")).weak());
        egui::Grid::new("types").num_columns(4).spacing([12.0, 6.0]).striped(true).show(ui, |ui| {
            for f in Famille::TOUTES {
                let cle = f.cle().to_string();
                ui.label(f.nom_affiche());
                let mut hex = r.couleurs_types.get(&cle).cloned().unwrap_or_else(|| theme::vers_hex(f.couleur_defaut()));
                if couleur(ui, &mut hex) {
                    r.couleurs_types.insert(cle.clone(), hex);
                }
                if r.couleurs_types.contains_key(&cle) {
                    if ui.small_button(tr("par défaut")).clicked() {
                        r.couleurs_types.remove(&cle);
                    }
                } else {
                    ui.label("");
                }
                if f == Famille::Dossier {
                    ui.label("");
                } else {
                    let mut exts = r.extensions.get(&cle).cloned().unwrap_or_default();
                    let avant = exts.clone();
                    liste(ui, ("ext", &cle), &mut exts, ',', 260.0);
                    if exts != avant {
                        if exts.is_empty() {
                            r.extensions.remove(&cle);
                        } else {
                            r.extensions.insert(cle.clone(), exts);
                        }
                    }
                }
                ui.end_row();
            }
        });
    });
}

fn age(ui: &mut egui::Ui, c: &mut Config) {
    let r = &mut c.reglages;
    section(ui, &tr("Échelle d'âge"), false, |ui| {
        ui.label(RichText::new(tr("La couleur d'un élément dépend de sa dernière modification ; entre deux paliers, elle change progressivement.")).weak());
        // Aperçu du dégradé
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(600.0), 14.0), egui::Sense::hover());
        let n = 120;
        for i in 0..n {
            let jours = (366f64.powf(i as f64 / n as f64)) - 1.0;
            let t = std::time::SystemTime::now() - std::time::Duration::from_secs_f64(jours * 86400.0);
            let x0 = rect.left() + rect.width() * i as f32 / n as f32;
            let x1 = rect.left() + rect.width() * (i + 1) as f32 / n as f32;
            ui.painter().rect_filled(egui::Rect::from_x_y_ranges(x0..=x1, rect.y_range()), 0.0, crate::fsmodel::couleur_age(Some(t)));
        }
        let mut retirer = None;
        for (i, p) in r.echelle_age.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut p.jours).range(0.0..=36500.0).speed(1.0).suffix(tr(" jours")));
                couleur(ui, &mut p.couleur);
                if supprimer(ui) {
                    retirer = Some(i);
                }
            });
        }
        if let Some(i) = retirer {
            r.echelle_age.remove(i);
        }
        ui.horizontal(|ui| {
            if ui.button(tr("+ Ajouter un palier")).clicked() {
                let jours = r.echelle_age.last().map(|p| p.jours * 2.0).unwrap_or(30.0);
                r.echelle_age.push(Palier { jours, couleur: "#888888".into() });
            }
            if ui.button(tr("Échelle par défaut")).clicked() {
                r.echelle_age = config::Reglages::default().echelle_age;
            }
        });
    });
}

fn zoom(ui: &mut egui::Ui, c: &mut Config) {
    let z = &mut c.reglages.zoom;
    section(ui, &tr("Vue zoom"), false, |ui| {
        egui::Grid::new("zoom").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Format des tuiles (largeur / hauteur)"));
            ui.add(egui::DragValue::new(&mut z.format_tuile).range(0.5..=3.0).speed(0.01));
            ui.end_row();
            ui.label(tr("Taille minimale pour montrer le contenu d'un dossier (px)"));
            ui.add(egui::DragValue::new(&mut z.seuil_contenu_px).range(10.0..=200.0));
            ui.end_row();
            ui.label(tr("Taille à partir de laquelle une miniature s'affiche (px)"));
            ui.add(egui::DragValue::new(&mut z.miniature_des_px).range(40.0..=600.0));
            ui.end_row();
            ui.label(tr("Mémoire des miniatures (Mo)"));
            ui.add(egui::DragValue::new(&mut z.cache_miniatures_mo).range(50..=8000).speed(10.0));
            ui.end_row();
            ui.label(tr("Miniatures demandées au plus par image"));
            ui.add(egui::DragValue::new(&mut z.miniatures_par_image).range(1..=100));
            ui.end_row();
            ui.label(tr("Délai pour reconnaître un double-clic (s)"));
            ui.add(egui::DragValue::new(&mut z.delai_double_clic).range(0.1..=1.0).speed(0.01));
            ui.end_row();
        });
        if ui.button(tr("Valeurs par défaut")).clicked() {
            *z = config::ReglagesZoom::default();
        }
    });
}

fn recherche(ui: &mut egui::Ui, c: &mut Config) {
    section(ui, &tr("Recherche et dossiers « bruit »"), false, |ui| {
        ui.horizontal(|ui| {
            ui.label(tr("Résultats au maximum"));
            ui.add(egui::DragValue::new(&mut c.reglages.recherche_max).range(100..=100_000).speed(50.0));
        });
        ui.label(tr("Dossiers ignorés par la recherche et atténués dans la vue zoom :"));
        liste(ui, "bruit", &mut c.bruit, ',', 600.0);
    });
}

fn favoris(ui: &mut egui::Ui, c: &mut Config) {
    section(ui, &tr("Favoris"), false, |ui| {
        let mut retirer = None;
        for (i, f) in c.favoris.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut f.nom).desired_width(160.0));
                chemin(ui, &mut f.chemin, 400.0);
                if supprimer(ui) {
                    retirer = Some(i);
                }
            });
        }
        if let Some(i) = retirer {
            c.favoris.remove(i);
        }
        if ui.button(tr("+ Ajouter un favori")).clicked() {
            c.favoris.push(Favori { nom: tr("Nouveau favori"), chemin: dirs::home_dir().unwrap_or_default() });
        }
    });
}

fn applis(ui: &mut egui::Ui, c: &mut Config) {
    section(ui, &tr("Applis pour ouvrir les fichiers"), false, |ui| {
        ui.label(RichText::new(tr("Programme : nom (s'il est dans le PATH) ou chemin complet ; %VARIABLES% acceptées. {chemin} = le fichier.")).weak());
        let mut retirer = None;
        for (i, a) in c.applis.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut a.nom).desired_width(120.0).hint_text(tr("nom")));
                ui.add(egui::TextEdit::singleline(&mut a.programme).desired_width(300.0).hint_text(tr("programme")));
                arguments(ui, ("appli", i), &mut a.arguments);
                if supprimer(ui) {
                    retirer = Some(i);
                }
            });
        }
        if let Some(i) = retirer {
            c.applis.remove(i);
        }
        if ui.button(tr("+ Ajouter une appli")).clicked() {
            c.applis.push(Appli { nom: tr("Nouvelle appli"), programme: String::new(), arguments: vec!["{chemin}".into()] });
        }
    });
}

fn regles(ui: &mut egui::Ui, c: &mut Config) {
    section(ui, &tr("Ouvrir avec"), false, |ui| {
        ui.label(RichText::new(tr("Pour ces extensions, ouvrir avec… Sans règle, le texte et le code demandent ; le reste s'ouvre avec Windows.")).weak());
        let noms: Vec<(String, String)> = [(config::INTEGRE.to_string(), tr("Intégré (visionneuse PDF, éditeur)")), (config::WINDOWS.to_string(), tr("Appli Windows par défaut"))]
            .into_iter()
            .chain(c.applis.iter().map(|a| (a.nom.clone(), a.nom.clone())))
            .collect();
        let mut retirer = None;
        for (i, r) in c.ouvrir_avec.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                liste(ui, ("regle", i), &mut r.extensions, ',', 220.0);
                ui.label("→");
                let actuel = noms.iter().find(|(k, _)| *k == r.avec).map(|(_, n)| n.clone()).unwrap_or(r.avec.clone());
                egui::ComboBox::from_id_salt(("avec", i)).selected_text(actuel).width(240.0).show_ui(ui, |ui| {
                    for (k, n) in &noms {
                        ui.selectable_value(&mut r.avec, k.clone(), n);
                    }
                });
                if supprimer(ui) {
                    retirer = Some(i);
                }
            });
        }
        if let Some(i) = retirer {
            c.ouvrir_avec.remove(i);
        }
        if ui.button(tr("+ Ajouter une règle")).clicked() {
            c.ouvrir_avec.push(Regle { extensions: Vec::new(), avec: config::INTEGRE.into() });
        }
    });
}

fn actions(ui: &mut egui::Ui, c: &mut Config) {
    section(ui, &tr("Actions perso"), false, |ui| {
        ui.label(RichText::new(tr("Boutons à gauche et dans le clic droit. {chemin} = l'élément visé, {dossier} = son dossier.")).weak());
        let mut retirer = None;
        for (i, a) in c.actions.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut a.nom).desired_width(170.0).hint_text(tr("nom")));
                ui.add(egui::TextEdit::singleline(&mut a.programme).desired_width(120.0).hint_text(tr("programme")));
                arguments(ui, ("action", i), &mut a.arguments);
                ui.checkbox(&mut a.fichiers, tr("fichiers"));
                ui.checkbox(&mut a.dossiers, tr("dossiers"));
                if supprimer(ui) {
                    retirer = Some(i);
                }
            });
        }
        if let Some(i) = retirer {
            c.actions.remove(i);
        }
        if ui.button(tr("+ Ajouter une action")).clicked() {
            c.actions.push(Action { nom: tr("Nouvelle action"), programme: String::new(), arguments: vec!["{chemin}".into()], fichiers: true, dossiers: true });
        }
    });
    let _ = trf;
}

#[cfg(test)]
mod tests {
    use super::decouper_arguments;

    #[test]
    fn arguments_avec_guillemets() {
        assert_eq!(decouper_arguments(r#"-d "{dossier}" wsl.exe"#), vec!["-d", "{dossier}", "wsl.exe"]);
        assert_eq!(decouper_arguments(r#""C:\Mon dossier\x" --flag"#), vec![r"C:\Mon dossier\x", "--flag"]);
    }
}
