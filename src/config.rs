//! Configuration perso : favoris, actions sur mesure, dossiers « bruit » atténués dans la vue zoom.
//! Fichier : %APPDATA%\explorateur\config.toml (créé avec des valeurs par défaut au premier lancement).

use crate::i18n::trf;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Favori {
    pub nom: String,
    pub chemin: PathBuf,
}

/// Une action lance un programme. Dans `arguments`, `{chemin}` est remplacé par l'élément visé
/// et `{dossier}` par son dossier (lui-même si c'est un dossier).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Action {
    pub nom: String,
    pub programme: String,
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(default = "vrai")]
    pub fichiers: bool,
    #[serde(default = "vrai")]
    pub dossiers: bool,
}

fn vrai() -> bool {
    true
}

/// Réglages d'apparence et de comportement (section `[reglages]` de config.toml, ou écran Réglages).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Reglages {
    /// « auto » (langue de Windows), « fr », « en », ou le code d'un fichier de langue ajouté.
    pub langue: String,
    /// « sombre » ou « clair ».
    pub theme: String,
    /// Couleur d'accent (sélection, chemin actif…), en #rrggbb.
    pub accent: String,
    /// Taille de l'interface : 1,0 = 100 %.
    pub taille_interface: f32,
    /// Dossiers ouverts au premier lancement (gauche, droite). Vide : dossier personnel et téléchargements.
    pub dossiers_depart: Vec<PathBuf>,
    /// Couleur par type de fichier (clés : image, video, audio, pdf, office, code, texte, donnees, police, archive,
    /// programme, autre, dossier). Absent : couleur par défaut.
    pub couleurs_types: BTreeMap<String, String>,
    /// Extensions à ranger dans un type (ex. code = ["nix", "zig"]).
    pub extensions: BTreeMap<String, Vec<String>>,
    /// Échelle d'âge : couleur atteinte à N jours ; entre deux paliers, la couleur est interpolée.
    pub echelle_age: Vec<Palier>,
    pub zoom: ReglagesZoom,
    /// Nombre maximal de résultats d'une recherche.
    pub recherche_max: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Palier {
    pub jours: f64,
    pub couleur: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ReglagesZoom {
    /// Format visé pour les tuiles (largeur / hauteur).
    pub format_tuile: f64,
    /// En dessous de cette taille à l'écran (px), on ne montre pas le contenu d'un dossier.
    pub seuil_contenu_px: f32,
    /// Taille à partir de laquelle une tuile de fichier montre sa miniature (px).
    pub miniature_des_px: f32,
    /// Mémoire maximale des miniatures (Mo).
    pub cache_miniatures_mo: usize,
    /// Nouvelles miniatures demandées au plus par image (évite d'engorger Windows en zoomant vite).
    pub miniatures_par_image: usize,
    /// Délai entre un clic et son action, pour reconnaître un double-clic (s).
    pub delai_double_clic: f64,
}

impl Default for ReglagesZoom {
    fn default() -> Self {
        ReglagesZoom {
            format_tuile: 1.5,
            seuil_contenu_px: 36.0,
            miniature_des_px: 110.0,
            cache_miniatures_mo: 600,
            miniatures_par_image: 12,
            delai_double_clic: 0.3,
        }
    }
}

impl Default for Reglages {
    fn default() -> Self {
        let palier = |jours: f64, couleur: &str| Palier { jours, couleur: couleur.into() };
        Reglages {
            langue: "auto".into(),
            theme: "sombre".into(),
            accent: "#f0b84a".into(),
            taille_interface: 1.0,
            dossiers_depart: Vec::new(),
            couleurs_types: BTreeMap::new(),
            extensions: BTreeMap::new(),
            echelle_age: vec![
                palier(0.0, "#ffd166"),
                palier(7.0, "#f4975a"),
                palier(31.0, "#d0646a"),
                palier(182.0, "#8a5c9e"),
                palier(365.0, "#3d4a66"),
            ],
            zoom: ReglagesZoom::default(),
            recherche_max: 5000,
        }
    }
}

/// Une appli qui peut ouvrir des fichiers. Dans `arguments`, `{chemin}` est remplacé par le fichier ;
/// dans `programme`, les variables d'environnement %COMME_CECI% sont développées.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Appli {
    pub nom: String,
    pub programme: String,
    #[serde(default = "arg_chemin")]
    pub arguments: Vec<String>,
}

fn arg_chemin() -> Vec<String> {
    vec!["{chemin}".into()]
}

/// Valeurs spéciales de `avec` dans une règle : l'éditeur de l'Explorateur, ou l'appli Windows par défaut.
pub const INTEGRE: &str = "integre";
pub const WINDOWS: &str = "windows";

/// « Ouvrir avec » : pour ces extensions, `avec` vaut "integre", "windows" ou le nom d'une appli de `applis`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Regle {
    pub extensions: Vec<String>,
    pub avec: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Config {
    #[serde(default)]
    pub favoris: Vec<Favori>,
    #[serde(default)]
    pub actions: Vec<Action>,
    /// Noms de dossiers atténués dans la vue zoom (sauvegardes, dépendances…).
    #[serde(default)]
    pub bruit: Vec<String>,
    /// Applis proposées pour ouvrir les fichiers (VS Code, Firefox…).
    #[serde(default)]
    pub applis: Vec<Appli>,
    /// Avec quoi ouvrir chaque type de fichier. Sans règle : le texte et le code demandent, le reste va à Windows.
    #[serde(default)]
    pub ouvrir_avec: Vec<Regle>,
    #[serde(default)]
    pub reglages: Reglages,
}

impl Config {
    pub fn chemin() -> PathBuf {
        dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("abysse").join("config.toml")
    }

    /// Reprend la configuration de l'ancien nom du projet (« explorateur ») si elle existe.
    fn migrer_ancien_nom() {
        let nouveau = Self::chemin();
        let ancien = dirs::config_dir().map(|d| d.join("explorateur").join("config.toml"));
        if let Some(ancien) = ancien.filter(|a| a.exists() && !nouveau.exists()) {
            if let Some(d) = nouveau.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::copy(ancien, &nouveau);
        }
    }

    pub fn charger() -> (Config, Option<String>) {
        Self::migrer_ancien_nom();
        let p = Self::chemin();
        match std::fs::read_to_string(&p) {
            Ok(s) => match toml::from_str::<Config>(&s) {
                Ok(mut c) => {
                    // Configuration d'une version précédente : on ajoute les applis et règles par défaut.
                    if c.applis.is_empty() {
                        let d = Self::defaut();
                        c.applis = d.applis;
                        if c.ouvrir_avec.is_empty() {
                            c.ouvrir_avec = d.ouvrir_avec;
                        }
                        let _ = c.enregistrer();
                    }
                    (c, None)
                }
                Err(e) => (Self::defaut(), Some(trf("Configuration illisible ({chemin}), valeurs par défaut utilisées : {erreur}", &[("chemin", &p.display()), ("erreur", &e)]))),
            },
            Err(_) => {
                let c = Self::defaut();
                let erreur = c.enregistrer().err().map(|e| trf("Impossible d'écrire {chemin} : {erreur}", &[("chemin", &p.display()), ("erreur", &e)]));
                (c, erreur)
            }
        }
    }

    pub fn enregistrer(&self) -> std::io::Result<()> {
        let p = Self::chemin();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let texte = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(p, texte)
    }

    /// La règle qui s'applique à une extension, s'il y en a une.
    pub fn regle(&self, ext: &str) -> Option<&str> {
        self.ouvrir_avec.iter().find(|r| r.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext))).map(|r| r.avec.as_str())
    }

    /// Retient « toujours ouvrir les .ext avec … » (remplace une règle précédente pour cette extension).
    pub fn memoriser(&mut self, ext: &str, avec: &str) {
        for r in &mut self.ouvrir_avec {
            r.extensions.retain(|e| !e.eq_ignore_ascii_case(ext));
        }
        self.ouvrir_avec.retain(|r| !r.extensions.is_empty());
        match self.ouvrir_avec.iter_mut().find(|r| r.avec == avec) {
            Some(r) => r.extensions.push(ext.to_string()),
            None => self.ouvrir_avec.push(Regle { extensions: vec![ext.to_string()], avec: avec.to_string() }),
        }
    }

    fn defaut() -> Config {
        let mut favoris = Vec::new();
        let mut ajouter = |nom: &str, p: Option<PathBuf>| {
            if let Some(p) = p.filter(|p| p.exists()) {
                favoris.push(Favori { nom: nom.into(), chemin: p });
            }
        };
        ajouter("Bureau", dirs::desktop_dir());
        ajouter("Documents", dirs::document_dir());
        ajouter("Téléchargements", dirs::download_dir());
        ajouter("Images", dirs::picture_dir());
        ajouter("Vidéos", dirs::video_dir());
        ajouter("Musique", dirs::audio_dir());

        let action = |nom: &str, programme: &str, arguments: &[&str], fichiers: bool| Action {
            nom: nom.into(),
            programme: programme.into(),
            arguments: arguments.iter().map(|s| s.to_string()).collect(),
            fichiers,
            dossiers: true,
        };
        Config {
            favoris,
            actions: vec![
                action("Ouvrir dans VS Code", "code", &["{chemin}"], true),
                action("Terminal ici", "wt", &["-d", "{dossier}"], false),
                action("WSL ici", "wt", &["-d", "{dossier}", "wsl.exe", "--cd", "{dossier}"], false),
                action("Afficher dans l'Explorateur Windows", "explorer", &["/select,{chemin}"], true),
            ],
            bruit: ["__MACOSX", ".git", "node_modules", "$RECYCLE.BIN", "System Volume Information", ".stfolder"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            applis: vec![
                Appli { nom: "VS Code".into(), programme: "code".into(), arguments: arg_chemin() },
                Appli { nom: "Notepad".into(), programme: "notepad".into(), arguments: arg_chemin() },
            ],
            ouvrir_avec: vec![Regle { extensions: vec!["pdf".into()], avec: INTEGRE.into() }],
            reglages: Reglages::default(),
        }
    }
}

/// Lance une action sur un élément. Essaie aussi `programme.cmd` (cas de VS Code sous Windows).
pub fn lancer(action: &Action, cible: &Path) -> Result<(), String> {
    let dossier = if cible.is_dir() { cible.to_path_buf() } else { cible.parent().map(Path::to_path_buf).unwrap_or_default() };
    let args: Vec<String> = action
        .arguments
        .iter()
        .map(|a| a.replace("{chemin}", &cible.display().to_string()).replace("{dossier}", &dossier.display().to_string()))
        .collect();
    let essai = |prog: &str| {
        let mut c = std::process::Command::new(prog);
        c.args(&args).current_dir(&dossier);
        #[cfg(windows)]
        if prog.ends_with(".cmd") {
            use std::os::windows::process::CommandExt;
            const SANS_FENETRE: u32 = 0x0800_0000;
            c.creation_flags(SANS_FENETRE);
        }
        c.spawn().map(|_| ())
    };
    match essai(&action.programme) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => essai(&format!("{}.cmd", action.programme))
            .map_err(|_| trf("« {programme} » introuvable : vérifie le programme dans la configuration", &[("programme", &action.programme)])),
        Err(e) => Err(trf("{nom} : {erreur}", &[("nom", &action.nom), ("erreur", &e)])),
    }
}

/// Ouvre un fichier avec une appli de la configuration.
pub fn lancer_appli(a: &Appli, cible: &Path) -> Result<(), String> {
    let args: Vec<String> = a.arguments.iter().map(|x| x.replace("{chemin}", &cible.display().to_string())).collect();
    crate::shell::executer(&developper(&a.programme), &args)
}

/// Développe les variables d'environnement écrites %COMME_CECI%.
pub fn developper(s: &str) -> String {
    let mut sortie = String::new();
    let mut reste = s;
    while let Some(i) = reste.find('%') {
        sortie.push_str(&reste[..i]);
        let apres = &reste[i + 1..];
        match apres.find('%') {
            Some(j) => {
                let nom = &apres[..j];
                match std::env::var(nom) {
                    Ok(v) => sortie.push_str(&v),
                    Err(_) => sortie.push_str(&format!("%{nom}%")),
                }
                reste = &apres[j + 1..];
            }
            None => {
                sortie.push('%');
                reste = apres;
                break;
            }
        }
    }
    sortie.push_str(reste);
    sortie
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regles_et_variables() {
        let mut c = Config::default();
        c.memoriser("md", INTEGRE);
        c.memoriser("rs", INTEGRE);
        c.memoriser("md", "Mon éditeur");
        assert_eq!(c.regle("MD"), Some("Mon éditeur"));
        assert_eq!(c.regle("rs"), Some(INTEGRE));
        assert_eq!(c.regle("pdf"), None);
        std::env::set_var("EXPLORATEUR_TEST", "C:/x");
        assert_eq!(developper("%EXPLORATEUR_TEST%/a/%INCONNUE_ZZ%"), "C:/x/a/%INCONNUE_ZZ%");
        assert_eq!(developper("sans variable"), "sans variable");
    }
}
