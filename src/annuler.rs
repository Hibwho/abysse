//! Journal des opérations, pour Ctrl+Z : renommage, copie, déplacement, corbeille, nouveau dossier.

use crate::i18n::{tr, trf};
use std::path::{Path, PathBuf};

pub enum Annulable {
    Renommage { de: PathBuf, vers: PathBuf },
    /// Annuler une copie = mettre les copies à la corbeille (récupérables, rien n'est perdu).
    Copie { crees: Vec<PathBuf> },
    /// (origine, arrivée) de chaque élément déplacé.
    Deplacement { paires: Vec<(PathBuf, PathBuf)> },
    Corbeille { chemins: Vec<PathBuf> },
    NouveauDossier(PathBuf),
}

impl Annulable {
    pub fn description(&self) -> String {
        let n = |v: usize| if v > 1 { trf("{n} éléments", &[("n", &v)]) } else { tr("1 élément") };
        match self {
            Annulable::Renommage { de, vers } => trf("renommage de « {de} » en « {vers} »", &[("de", &nom(de)), ("vers", &nom(vers))]),
            Annulable::Copie { crees } => trf("copie de {elements}", &[("elements", &n(crees.len()))]),
            Annulable::Deplacement { paires } => trf("déplacement de {elements}", &[("elements", &n(paires.len()))]),
            Annulable::Corbeille { chemins } => trf("mise à la corbeille de {elements}", &[("elements", &n(chemins.len()))]),
            Annulable::NouveauDossier(p) => trf("création du dossier « {nom} »", &[("nom", &nom(p))]),
        }
    }

    /// Défait l'opération. Renvoie le dossier à relire et un message.
    pub fn defaire(self) -> Result<String, String> {
        let quoi = self.description();
        match self {
            Annulable::Renommage { de, vers } => {
                if de.exists() {
                    return Err(trf("Impossible d'annuler : « {nom} » existe de nouveau.", &[("nom", &nom(&de))]));
                }
                std::fs::rename(&vers, &de).map_err(|e| trf("Annulation du renommage impossible : {erreur}", &[("erreur", &e)]))?;
            }
            Annulable::Copie { crees } => {
                let encore: Vec<&PathBuf> = crees.iter().filter(|p| p.exists()).collect();
                trash::delete_all(encore).map_err(|e| trf("Annulation de la copie impossible : {erreur}", &[("erreur", &e)]))?;
            }
            Annulable::Deplacement { paires } => {
                let mut erreurs = Vec::new();
                for (origine, arrivee) in paires.iter().rev() {
                    if origine.exists() {
                        erreurs.push(trf("« {nom} » existe de nouveau à l'origine", &[("nom", &nom(origine))]));
                        continue;
                    }
                    if let Err(e) = remettre(arrivee, origine) {
                        erreurs.push(trf("{nom} : {erreur}", &[("nom", &nom(arrivee)), ("erreur", &e)]));
                    }
                }
                if !erreurs.is_empty() {
                    return Err(trf("Annulation partielle : {erreurs}", &[("erreurs", &erreurs.join(" ; "))]));
                }
            }
            Annulable::Corbeille { chemins } => restaurer(&chemins)?,
            Annulable::NouveauDossier(p) => {
                std::fs::remove_dir(&p).map_err(|_| trf("« {nom} » n'est plus vide : supprime-le à la main si besoin.", &[("nom", &nom(&p))]))?;
            }
        }
        Ok(trf("Annulé : {quoi}", &[("quoi", &quoi)]))
    }
}

fn nom(p: &Path) -> String {
    crate::fsmodel::nom_court(p)
}

/// Remet un élément à sa place : renommage, ou copie puis suppression s'il a changé de disque.
fn remettre(de: &Path, vers: &Path) -> std::io::Result<()> {
    if std::fs::rename(de, vers).is_ok() {
        return Ok(());
    }
    copier_rec(de, vers)?;
    if de.is_dir() { std::fs::remove_dir_all(de) } else { std::fs::remove_file(de) }
}

fn copier_rec(src: &Path, dest: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dest)?;
        for e in std::fs::read_dir(src)? {
            let e = e?;
            copier_rec(&e.path(), &dest.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(src, dest).map(|_| ())
    }
}

/// Sort de la corbeille Windows les éléments mis à la corbeille (le plus récent pour chaque chemin).
#[cfg(any(windows, all(unix, not(target_os = "macos"))))]
fn restaurer(chemins: &[PathBuf]) -> Result<(), String> {
    use trash::os_limited;
    let liste = os_limited::list().map_err(|e| trf("Lecture de la corbeille impossible : {erreur}", &[("erreur", &e)]))?;
    let mut a_rendre = Vec::new();
    for c in chemins {
        let plus_recent = liste
            .iter()
            .filter(|it| it.original_parent.join(&it.name) == *c)
            .max_by_key(|it| it.time_deleted)
            .cloned();
        match plus_recent {
            Some(it) => a_rendre.push(it),
            None => return Err(trf("« {nom} » n'est plus dans la corbeille.", &[("nom", &nom(c))])),
        }
    }
    os_limited::restore_all(a_rendre).map_err(|e| trf("Restauration impossible : {erreur}", &[("erreur", &e)]))
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn restaurer(_chemins: &[PathBuf]) -> Result<(), String> {
    Err(tr("Restauration depuis la corbeille indisponible sur ce système"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annuler_renommage_deplacement_dossier() {
        let base = std::env::temp_dir().join(format!("abysse-annuler-{}", std::process::id()));
        std::fs::create_dir_all(base.join("dest")).unwrap();
        std::fs::write(base.join("a.txt"), "x").unwrap();

        std::fs::rename(base.join("a.txt"), base.join("b.txt")).unwrap();
        Annulable::Renommage { de: base.join("a.txt"), vers: base.join("b.txt") }.defaire().unwrap();
        assert!(base.join("a.txt").exists() && !base.join("b.txt").exists());

        std::fs::rename(base.join("a.txt"), base.join("dest").join("a.txt")).unwrap();
        Annulable::Deplacement { paires: vec![(base.join("a.txt"), base.join("dest").join("a.txt"))] }.defaire().unwrap();
        assert!(base.join("a.txt").exists());

        std::fs::create_dir(base.join("nouveau")).unwrap();
        Annulable::NouveauDossier(base.join("nouveau")).defaire().unwrap();
        assert!(!base.join("nouveau").exists());

        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn annuler_corbeille() {
        let base = std::env::temp_dir().join(format!("abysse-corbeille-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let f = base.join("a-restaurer.txt");
        std::fs::write(&f, "x").unwrap();
        trash::delete(&f).unwrap();
        assert!(!f.exists());
        // Sans vraie corbeille (serveurs d'intégration continue), le fichier est supprimé pour de bon :
        // rien à restaurer, le test n'a pas de sens ici.
        let dans_corbeille = trash::os_limited::list().map(|l| l.iter().any(|it| it.original_parent.join(&it.name) == f)).unwrap_or(false);
        if !dans_corbeille {
            eprintln!("corbeille Windows indisponible sur ce système : test de restauration ignoré");
            let _ = std::fs::remove_dir_all(&base);
            return;
        }
        Annulable::Corbeille { chemins: vec![f.clone()] }.defaire().unwrap();
        assert!(f.exists(), "le fichier revient de la corbeille");
        std::fs::remove_dir_all(base).unwrap();
    }
}
