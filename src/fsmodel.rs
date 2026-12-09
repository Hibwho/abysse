//! Lecture des dossiers, tri naturel, familles de fichiers, tailles et âges.

use crate::i18n::{tr, trf};
use eframe::egui::Color32;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Famille {
    Dossier,
    Image,
    Video,
    Audio,
    Pdf,
    Office,
    Code,
    Texte,
    Donnees,
    Police,
    Archive,
    Programme,
    Autre,
}

impl Famille {
    pub fn depuis_ext(ext: &str) -> Famille {
        use Famille::*;
        if let Some(f) = crate::theme::famille_perso(ext) {
            return f;
        }
        match ext {
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "ico" | "tif" | "tiff" | "heic" | "avif" => Image,
            "mp4" | "mov" | "mkv" | "webm" | "avi" | "wmv" | "m4v" => Video,
            "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" => Audio,
            "pdf" => Pdf,
            "doc" | "docx" | "xls" | "xlsx" | "xlsm" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "pub" => Office,
            "rs" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "py" | "html" | "htm" | "css" | "scss" | "php" | "sh"
            | "ps1" | "cmd" | "bat" | "vbs" | "c" | "cpp" | "h" | "hpp" | "java" | "go" | "cs" | "lua" | "rb" | "swift"
            | "kt" | "vue" | "svelte" => Code,
            "md" | "txt" | "rtf" | "log" | "rst" => Texte,
            "json" | "csv" | "sql" | "toml" | "yaml" | "yml" | "xml" | "ini" | "conf" | "env" | "lock" | "tsv" => Donnees,
            "ttf" | "otf" | "woff" | "woff2" => Police,
            "zip" | "rar" | "7z" | "gz" | "tar" | "xz" | "bz2" | "zst" | "iso" => Archive,
            "exe" | "msi" | "lnk" | "dll" | "appx" | "msix" => Programme,
            _ => Autre,
        }
    }

    pub fn nom_affiche(self) -> String {
        use Famille::*;
        match self {
            Dossier => tr("Dossier"),
            Image => tr("Image"),
            Video => tr("Vidéo"),
            Audio => tr("Audio"),
            Pdf => tr("PDF"),
            Office => tr("Office"),
            Code => tr("Code"),
            Texte => tr("Texte"),
            Donnees => tr("Données"),
            Police => tr("Police"),
            Archive => tr("Archive"),
            Programme => tr("Programme"),
            Autre => tr("Autre"),
        }
    }

    /// Clé utilisée dans config.toml.
    pub fn cle(self) -> &'static str {
        use Famille::*;
        match self {
            Dossier => "dossier",
            Image => "image",
            Video => "video",
            Audio => "audio",
            Pdf => "pdf",
            Office => "office",
            Code => "code",
            Texte => "texte",
            Donnees => "donnees",
            Police => "police",
            Archive => "archive",
            Programme => "programme",
            Autre => "autre",
        }
    }

    pub const TOUTES: [Famille; 13] = [
        Famille::Dossier,
        Famille::Image,
        Famille::Video,
        Famille::Audio,
        Famille::Pdf,
        Famille::Office,
        Famille::Code,
        Famille::Texte,
        Famille::Donnees,
        Famille::Police,
        Famille::Archive,
        Famille::Programme,
        Famille::Autre,
    ];

    pub fn depuis_cle(cle: &str) -> Option<Famille> {
        Self::TOUTES.into_iter().find(|f| f.cle() == cle)
    }

    pub fn couleur(self) -> Color32 {
        crate::theme::couleur_famille(self).unwrap_or_else(|| self.couleur_defaut())
    }

    pub fn couleur_defaut(self) -> Color32 {
        use Famille::*;
        let h = match self {
            Dossier => 0x8a93a3,
            Image => 0x3fb6a8,
            Video => 0x9b7cf0,
            Audio => 0x58c0d8,
            Pdf => 0xe8735a,
            Office => 0x4c8bf5,
            Code => 0xe2b33c,
            Texte => 0x9fb6cc,
            Donnees => 0x7cc46a,
            Police => 0xd77bb5,
            Archive => 0xb08a5a,
            Programme => 0xc9a0ff,
            Autre => 0x6b7280,
        };
        hex(h)
    }
}

pub const fn hex(h: u32) -> Color32 {
    Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

#[derive(Clone, Debug)]
pub struct Entree {
    pub nom: String,
    pub chemin: PathBuf,
    pub dossier: bool,
    pub taille: u64,
    pub modif: Option<SystemTime>,
    pub ext: String,
    pub cache: bool,
    pub famille: Famille,
}

/// Lit un dossier : dossiers d'abord, puis tri naturel (« fichier 2 » avant « fichier 10 »).
pub fn lire_dossier(dossier: &Path) -> std::io::Result<Vec<Entree>> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(dossier)? {
        let Ok(e) = e else { continue };
        let chemin = e.path();
        let nom = e.file_name().to_string_lossy().into_owned();
        let meta = match e.metadata() {
            Ok(m) if m.file_type().is_symlink() => std::fs::metadata(&chemin).unwrap_or(m),
            Ok(m) => m,
            Err(_) => continue,
        };
        let est_dossier = meta.is_dir();
        let ext = if est_dossier {
            String::new()
        } else {
            chemin.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default()
        };
        v.push(Entree {
            famille: if est_dossier { Famille::Dossier } else { Famille::depuis_ext(&ext) },
            cache: est_cache(&nom, &meta),
            nom,
            chemin,
            dossier: est_dossier,
            taille: if est_dossier { 0 } else { meta.len() },
            modif: meta.modified().ok(),
            ext,
        });
    }
    v.sort_by(|a, b| b.dossier.cmp(&a.dossier).then_with(|| cmp_naturel(&a.nom, &b.nom)));
    Ok(v)
}

/// Une entrée à partir de métadonnées déjà lues (la recherche en a besoin pour ne pas relire le disque).
pub fn entree_meta(chemin: PathBuf, nom: String, meta: &std::fs::Metadata) -> Entree {
    let dossier = meta.is_dir();
    let ext = if dossier { String::new() } else { chemin.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() };
    Entree {
        famille: if dossier { Famille::Dossier } else { Famille::depuis_ext(&ext) },
        cache: est_cache(&nom, meta),
        nom,
        chemin,
        dossier,
        taille: if dossier { 0 } else { meta.len() },
        modif: meta.modified().ok(),
        ext,
    }
}

#[cfg(windows)]
fn est_cache(_nom: &str, m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const CACHE: u32 = 0x2;
    const SYSTEME: u32 = 0x4;
    m.file_attributes() & (CACHE | SYSTEME) != 0
}

#[cfg(not(windows))]
fn est_cache(nom: &str, _m: &std::fs::Metadata) -> bool {
    nom.starts_with('.')
}

/// Comparaison « naturelle », insensible à la casse : les suites de chiffres sont comparées comme des nombres.
pub fn cmp_naturel(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = a.peek().copied().filter(|c| c.is_ascii_digit()) {
                    na.push(c);
                    a.next();
                }
                let mut nb = String::new();
                while let Some(c) = b.peek().copied().filter(|c| c.is_ascii_digit()) {
                    nb.push(c);
                    b.next();
                }
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                let o = x.to_lowercase().cmp(y.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn virgule(x: f64) -> String {
    format!("{x:.1}").replace('.', &tr(","))
}

pub fn taille_txt(o: u64) -> String {
    const KO: u64 = 1024;
    if o < KO {
        trf("{n} o", &[("n", &o)])
    } else if o < KO * KO {
        trf("{n} Ko", &[("n", &((o + 512) / KO))])
    } else if o < KO * KO * KO {
        trf("{n} Mo", &[("n", &virgule(o as f64 / (KO * KO) as f64))])
    } else {
        trf("{n} Go", &[("n", &virgule(o as f64 / (KO * KO * KO) as f64))])
    }
}

fn secondes(m: Option<SystemTime>) -> Option<f64> {
    let m = m?;
    Some(SystemTime::now().duration_since(m).map(|d| d.as_secs_f64()).unwrap_or(0.0))
}

/// Âge abrégé : 3 MIN, 1 H, 2 J, 4 S, 3 MOIS, 2 ANS.
pub fn age_txt(m: Option<SystemTime>) -> String {
    let Some(s) = secondes(m) else { return String::new() };
    let min = s / 60.0;
    let j = min / 1440.0;
    if min < 60.0 {
        trf("{n} MIN", &[("n", &(min.floor() as u64).max(1))])
    } else if min < 1440.0 {
        trf("{n} H", &[("n", &((min / 60.0).floor() as u64))])
    } else if j < 7.0 {
        trf("{n} J", &[("n", &(j.floor() as u64))])
    } else if j < 31.0 {
        trf("{n} S", &[("n", &((j / 7.0).floor() as u64))])
    } else if j < 365.0 {
        trf("{n} MOIS", &[("n", &((j / 30.4).floor() as u64).max(1))])
    } else {
        let a = (j / 365.0).floor() as u64;
        if a > 1 { trf("{n} ANS", &[("n", &a)]) } else { trf("{n} AN", &[("n", &a)]) }
    }
}

/// Échelle d'ancienneté continue (logarithme du nombre de jours) entre les paliers des réglages.
pub fn couleur_age(m: Option<SystemTime>) -> Color32 {
    let paliers = crate::theme::paliers_age();
    let froid = paliers.last().map(|p| p.1).unwrap_or(hex(0x3d4a66));
    let Some(s) = secondes(m) else { return froid };
    let pos = |j: f64| (1.0 + j.max(0.0)).ln();
    let t = pos(s / 86400.0);
    if t <= pos(paliers[0].0) {
        return paliers[0].1;
    }
    for w in paliers.windows(2) {
        let (t0, t1) = (pos(w[0].0), pos(w[1].0));
        if t <= t1 {
            let f = ((t - t0) / (t1 - t0).max(1e-9)).clamp(0.0, 1.0) as f32;
            let (a, b) = (w[0].1, w[1].1);
            let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
            return Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()));
        }
    }
    froid
}

pub fn date_txt(m: Option<SystemTime>) -> String {
    match m {
        Some(m) => {
            let d: chrono::DateTime<chrono::Local> = m.into();
            d.format("%d/%m/%Y %H:%M").to_string()
        }
        None => String::new(),
    }
}

/// Nom court d'un chemin : le dernier élément, ou le chemin entier pour une racine (« D:\ »).
pub fn nom_court(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

pub fn lecteurs() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        (b'A'..=b'Z').map(|c| PathBuf::from(format!("{}:\\", c as char))).filter(|p| p.exists()).collect()
    }
    #[cfg(not(windows))]
    {
        let mut v = vec![PathBuf::from("/")];
        if let Some(h) = dirs::home_dir() {
            v.push(h);
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tri_naturel() {
        let mut v = vec!["fichier10", "Fichier2", "fichier1", "b", "A"];
        v.sort_by(|a, b| cmp_naturel(a, b));
        assert_eq!(v, ["A", "b", "fichier1", "Fichier2", "fichier10"]);
    }

    #[test]
    fn tailles() {
        assert_eq!(taille_txt(500), "500 o");
        assert_eq!(taille_txt(2048), "2 Ko");
        assert_eq!(taille_txt(1_363_149), "1,3 Mo");
    }

    #[test]
    fn ages() {
        use std::time::Duration;
        let il_y_a = |s: u64| Some(SystemTime::now() - Duration::from_secs(s));
        assert_eq!(age_txt(il_y_a(180)), "3 MIN");
        assert_eq!(age_txt(il_y_a(3600 * 5)), "5 H");
        assert_eq!(age_txt(il_y_a(86400 * 2)), "2 J");
        assert_eq!(age_txt(il_y_a(86400 * 28)), "4 S");
        assert_eq!(age_txt(il_y_a(86400 * 100)), "3 MOIS");
        assert_eq!(age_txt(il_y_a(86400 * 800)), "2 ANS");
    }
}
