//! Apparence et réglages appliqués : palette (sombre ou claire), couleur d'accent, couleurs des types de fichiers,
//! échelle d'âge, réglages de la vue zoom. Lu partout dans le code, modifié depuis l'écran Réglages.

use crate::config::{Reglages, ReglagesZoom};
use crate::fsmodel::Famille;
use eframe::egui::{self, Color32, Stroke};
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

/// Les couleurs de l'interface. Les pastilles et bulles posées sur les tuiles restent sombres dans les deux thèmes.
#[derive(Clone, Copy)]
pub struct Palette {
    pub accent: Color32,
    /// Résultat de recherche.
    pub trouve: Color32,
    pub danger: Color32,
    pub fond_zoom: Color32,
    /// Fond des dossiers selon la profondeur.
    pub fonds: [Color32; 6],
    pub carte: Color32,
    pub groupe: Color32,
    pub page_vide: Color32,
    pub bord: Color32,
    pub bord_panneau: Color32,
    pub texte: Color32,
    pub texte_dossier: Color32,
    pub texte_doux: Color32,
    pub texte_pale: Color32,
    /// Bande d'en-tête des tuiles et son texte.
    pub bande: Color32,
    pub texte_bande: Color32,
    /// Voile sur ce qui ne correspond pas à une recherche.
    pub voile: Color32,
    pub sombre: bool,
}

const fn hex(h: u32) -> Color32 {
    Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

const SOMBRE: Palette = Palette {
    accent: hex(0xf0b84a),
    trouve: hex(0xffd166),
    danger: hex(0xe8735a),
    fond_zoom: hex(0x0d0f13),
    fonds: [hex(0x14171c), hex(0x1a1e24), hex(0x1f242b), hex(0x252a33), hex(0x2a303a), hex(0x303642)],
    carte: hex(0x1e2229),
    groupe: hex(0x171a20),
    page_vide: hex(0x2a2f38),
    bord: hex(0x343a45),
    bord_panneau: hex(0x2b3039),
    texte: Color32::WHITE,
    texte_dossier: Color32::from_gray(235),
    texte_doux: Color32::from_gray(140),
    texte_pale: Color32::from_gray(110),
    bande: Color32::from_rgba_premultiplied(5, 6, 8, 150),
    texte_bande: Color32::WHITE,
    voile: Color32::from_rgba_premultiplied(3, 4, 5, 170),
    sombre: true,
};

const CLAIR: Palette = Palette {
    accent: hex(0xc7861a),
    trouve: hex(0xd99a00),
    danger: hex(0xc8432b),
    fond_zoom: hex(0xe9ebef),
    fonds: [hex(0xf4f5f7), hex(0xeceef2), hex(0xe3e6eb), hex(0xdadee4), hex(0xd1d6dd), hex(0xc8ced6)],
    carte: hex(0xffffff),
    groupe: hex(0xf7f8fa),
    page_vide: hex(0xdfe3e8),
    bord: hex(0xc3c9d2),
    bord_panneau: hex(0xc9ced6),
    texte: hex(0x16191e),
    texte_dossier: hex(0x101317),
    texte_doux: hex(0x5d6570),
    texte_pale: hex(0x8a919b),
    bande: Color32::from_rgba_premultiplied(230, 232, 236, 210),
    texte_bande: hex(0x16191e),
    voile: Color32::from_rgba_premultiplied(200, 204, 210, 170),
    sombre: false,
};

struct Etat {
    palette: Palette,
    couleurs_types: HashMap<Famille, Color32>,
    extensions: HashMap<String, Famille>,
    age: Vec<(f64, Color32)>,
    zoom: ReglagesZoom,
    recherche_max: usize,
    taille: f32,
}

static ETAT: LazyLock<RwLock<Etat>> = LazyLock::new(|| RwLock::new(construire(&Reglages::default())));

fn construire(r: &Reglages) -> Etat {
    let mut palette = if r.theme == "clair" { CLAIR } else { SOMBRE };
    if let Some(c) = depuis_hex(&r.accent) {
        palette.accent = c;
    }
    let couleurs_types = r.couleurs_types.iter().filter_map(|(k, v)| Some((Famille::depuis_cle(k)?, depuis_hex(v)?))).collect();
    let mut extensions = HashMap::new();
    for (k, exts) in &r.extensions {
        if let Some(f) = Famille::depuis_cle(k) {
            for e in exts {
                extensions.insert(e.trim_start_matches('.').to_lowercase(), f);
            }
        }
    }
    let mut age: Vec<(f64, Color32)> = r.echelle_age.iter().filter_map(|p| Some((p.jours.max(0.0), depuis_hex(&p.couleur)?))).collect();
    age.sort_by(|a, b| a.0.total_cmp(&b.0));
    if age.len() < 2 {
        age = vec![(0.0, hex(0xffd166)), (365.0, hex(0x3d4a66))];
    }
    Etat { palette, couleurs_types, extensions, age, zoom: r.zoom.clone(), recherche_max: r.recherche_max.max(1), taille: r.taille_interface.clamp(0.6, 2.5) }
}

/// Applique des réglages (au démarrage et à chaque modification dans l'écran Réglages).
pub fn appliquer(r: &Reglages, ctx: &egui::Context) {
    let etat = construire(r);
    ctx.set_visuals(visuels_de(&etat.palette));
    ctx.set_zoom_factor(etat.taille);
    if let Ok(mut e) = ETAT.write() {
        *e = etat;
    }
}

pub fn pal() -> Palette {
    ETAT.read().map(|e| e.palette).unwrap_or(SOMBRE)
}

pub fn couleur_famille(f: Famille) -> Option<Color32> {
    ETAT.read().ok().and_then(|e| e.couleurs_types.get(&f).copied())
}

pub fn famille_perso(ext: &str) -> Option<Famille> {
    ETAT.read().ok().and_then(|e| e.extensions.get(ext).copied())
}

pub fn paliers_age() -> Vec<(f64, Color32)> {
    ETAT.read().map(|e| e.age.clone()).unwrap_or_default()
}

pub fn zoom() -> ReglagesZoom {
    ETAT.read().map(|e| e.zoom.clone()).unwrap_or_default()
}

pub fn recherche_max() -> usize {
    ETAT.read().map(|e| e.recherche_max).unwrap_or(5000)
}

fn visuels_de(p: &Palette) -> egui::Visuals {
    let mut v = if p.sombre { egui::Visuals::dark() } else { egui::Visuals::light() };
    if p.sombre {
        v.panel_fill = hex(0x15181d);
        v.window_fill = hex(0x1a1d23);
        v.extreme_bg_color = hex(0x0f1115);
        v.faint_bg_color = hex(0x1a1d23);
        v.selection.bg_fill = p.accent.gamma_multiply(0.3);
    } else {
        v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    }
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.hyperlink_color = p.accent;
    v
}

/// « #f0b84a » ou « f0b84a » → couleur.
pub fn depuis_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(hex(v))
}

pub fn vers_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// Texte lisible (blanc ou noir) sur une couleur donnée.
pub fn texte_sur(c: Color32) -> Color32 {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if l > 150.0 { Color32::from_gray(20) } else { Color32::WHITE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn couleurs_hex() {
        assert_eq!(depuis_hex("#f0b84a"), Some(hex(0xf0b84a)));
        assert_eq!(depuis_hex("F0B84A"), Some(hex(0xf0b84a)));
        assert_eq!(depuis_hex("rouge"), None);
        assert_eq!(vers_hex(hex(0x0a0b0c)), "#0a0b0c");
    }
}
