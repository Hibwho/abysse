//! Traductions. Le texte français du code sert de clé ; `lang/en.toml` donne l'anglais.
//! Pour ajouter une langue : copier `lang/en.toml` en `xx.toml` dans le dossier `lang` de la configuration
//! (%APPDATA%\abysse\lang\), traduire les valeurs, puis choisir la langue dans les Réglages.

use std::collections::HashMap;
use std::fmt::Display;
use std::path::PathBuf;
use std::sync::{LazyLock, RwLock};

const ANGLAIS: &str = include_str!("../lang/en.toml");

static TABLE: LazyLock<RwLock<HashMap<String, String>>> = LazyLock::new(|| RwLock::new(HashMap::new()));

/// Dossier des fichiers de langue ajoutés par l'utilisateur.
pub fn dossier_langues() -> PathBuf {
    crate::config::Config::chemin().with_file_name("lang")
}

/// Langues proposées : (code, nom affiché).
pub fn langues_disponibles() -> Vec<(String, String)> {
    let mut v = vec![("auto".to_string(), tr("Automatique (langue de Windows)")), ("fr".into(), "Français".into()), ("en".into(), "English".into())];
    if let Ok(rd) = std::fs::read_dir(dossier_langues()) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "toml") {
                if let Some(code) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) {
                    if !v.iter().any(|(c, _)| *c == code) {
                        v.push((code.clone(), code));
                    }
                }
            }
        }
    }
    v
}

/// Choisit la langue de l'interface (« auto », « fr », « en » ou le code d'un fichier ajouté).
pub fn choisir(code: &str) {
    let code = if code == "auto" { langue_systeme() } else { code.to_string() };
    let table = match code.as_str() {
        "fr" => HashMap::new(),
        "en" => lire(ANGLAIS),
        autre => std::fs::read_to_string(dossier_langues().join(format!("{autre}.toml"))).map(|t| lire(&t)).unwrap_or_else(|_| lire(ANGLAIS)),
    };
    if let Ok(mut t) = TABLE.write() {
        *t = table;
    }
}

fn lire(texte: &str) -> HashMap<String, String> {
    toml::from_str::<HashMap<String, String>>(texte).unwrap_or_default()
}

/// Le texte dans la langue choisie (le français tel quel s'il n'y a pas de traduction).
pub fn tr(fr: &str) -> String {
    TABLE.read().ok().and_then(|t| t.get(fr).cloned()).unwrap_or_else(|| fr.to_string())
}

/// Comme `tr`, puis remplace les {noms} par des valeurs : trf("{n} élément(s)", &[("n", &3)]).
pub fn trf(fr: &str, valeurs: &[(&str, &dyn Display)]) -> String {
    let mut s = tr(fr);
    for (k, v) in valeurs {
        s = s.replace(&format!("{{{k}}}"), &v.to_string());
    }
    s
}

/// « fr » si Windows est en français, « en » sinon (ou la langue d'un fichier ajouté qui correspond).
fn langue_systeme() -> String {
    let code = locale_systeme().to_lowercase();
    let court = code.split(['-', '_']).next().unwrap_or("en").to_string();
    if court == "fr" || court == "en" || dossier_langues().join(format!("{court}.toml")).exists() {
        court
    } else {
        "en".into()
    }
}

#[cfg(windows)]
fn locale_systeme() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut tampon = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut tampon) };
    if n > 1 {
        String::from_utf16_lossy(&tampon[..(n as usize - 1)])
    } else {
        "en".into()
    }
}

#[cfg(not(windows))]
fn locale_systeme() -> String {
    std::env::var("LANG").unwrap_or_else(|_| "en".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traduction_et_valeurs() {
        // Sans changer la langue de l'appli (les autres tests attendent le français).
        let en = lire(ANGLAIS);
        assert!(!en.is_empty(), "lang/en.toml doit se lire");
        assert_eq!(en.get("Réglages").map(String::as_str), Some("Settings"));
        assert_eq!(trf("{n} élément(s)", &[("n", &3)]), "3 élément(s)");
    }

    /// Les littéraux passés à la fonction de traduction dans un texte source (hors commentaires de ligne).
    fn litteraux_traduits(source: &str) -> Vec<String> {
        let code: String = source.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        let c: Vec<char> = code.chars().collect();
        let mut trouves = Vec::new();
        let mut i = 0;
        while i < c.len() {
            // Le nom de la fonction (court ou avec « f »), suivi de la parenthèse, et pas la fin d'un autre identifiant.
            let debut_ok = i == 0 || !(c[i - 1].is_alphanumeric() || c[i - 1] == '_');
            let longueur = if debut_ok && c[i..].starts_with(&['t', 'r', 'f', '(']) {
                4
            } else if debut_ok && c[i..].starts_with(&['t', 'r', '(']) {
                3
            } else {
                i += 1;
                continue;
            };
            let mut j = i + longueur;
            while j < c.len() && c[j].is_whitespace() {
                j += 1;
            }
            i = j.max(i + 1);
            if j >= c.len() || c[j] != '"' {
                continue; // une variable plutôt qu'un littéral
            }
            j += 1;
            let mut texte = String::new();
            while j < c.len() && c[j] != '"' {
                if c[j] == '\\' && j + 1 < c.len() {
                    j += 1;
                    texte.push(match c[j] {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        autre => autre,
                    });
                } else {
                    texte.push(c[j]);
                }
                j += 1;
            }
            trouves.push(texte);
            i = j;
        }
        trouves
    }

    /// Garde-fou : tout texte passé à `tr`/`trf` dans `src/*.rs` doit avoir sa clé dans `lang/en.toml`.
    #[test]
    fn toutes_les_cles_sont_traduites() {
        let en = lire(ANGLAIS);
        let mut manquantes = Vec::new();
        let dossier = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        for entree in std::fs::read_dir(dossier).expect("dossier src") {
            let chemin = entree.expect("entrée").path();
            if chemin.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let source = std::fs::read_to_string(&chemin).expect("lecture du source");
            let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
            for cle in litteraux_traduits(&source) {
                if !en.contains_key(&cle) {
                    manquantes.push(format!("{nom} : {cle:?}"));
                }
            }
        }
        assert!(manquantes.is_empty(), "clés absentes de lang/en.toml :\n{}", manquantes.join("\n"));
    }

    #[test]
    fn emplacements_identiques_dans_la_traduction() {
        // Chaque {nom} de la clé française doit se retrouver dans l'anglais.
        fn emplacements(s: &str) -> Vec<String> {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|m| m.split_once('}').map(|(n, _)| n.to_string()))
                .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_'))
                .collect();
            v.sort();
            v
        }
        for (fr, en) in lire(ANGLAIS) {
            assert_eq!(emplacements(&fr), emplacements(&en), "emplacements différents pour {fr:?}");
        }
    }
}
