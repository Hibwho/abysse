//! Copie et déplacement en arrière-plan : progression, annulation en cours de route, choix en cas de conflit.
//! Les dates de modification sont conservées (l'âge en couleur reste juste après une copie).

use eframe::egui;
use crate::i18n::trf;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Que faire quand un élément du même nom existe déjà à l'arrivée.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Conflit {
    /// Écraser les fichiers (les dossiers sont fusionnés).
    Remplacer,
    /// Laisser l'existant, ne pas copier cet élément.
    Ignorer,
    /// Garder les deux : la copie s'appelle « nom (2) ».
    GarderLesDeux,
}

#[derive(Clone, Debug)]
pub struct Op {
    pub sources: Vec<PathBuf>,
    pub dest: PathBuf,
    pub deplacer: bool,
    pub conflit: Conflit,
}

impl Op {
    pub fn titre(&self) -> String {
        let dest = self.dest.display();
        match (self.sources.as_slice(), self.deplacer) {
            ([un], true) => trf("Déplacer « {nom} » vers {dest}", &[("nom", &crate::fsmodel::nom_court(un)), ("dest", &dest)]),
            ([un], false) => trf("Copier « {nom} » vers {dest}", &[("nom", &crate::fsmodel::nom_court(un)), ("dest", &dest)]),
            (v, true) => trf("Déplacer {n} éléments vers {dest}", &[("n", &v.len()), ("dest", &dest)]),
            (v, false) => trf("Copier {n} éléments vers {dest}", &[("n", &v.len()), ("dest", &dest)]),
        }
    }

    /// Les éléments qui existent déjà à l'arrivée (hors déplacement dans le même dossier).
    pub fn conflits(&self) -> Vec<PathBuf> {
        self.sources
            .iter()
            .filter(|s| !(self.deplacer && s.parent() == Some(self.dest.as_path())))
            .filter_map(|s| s.file_name().map(|n| self.dest.join(n)))
            .filter(|d| d.exists())
            .collect()
    }
}

#[derive(Default, Clone)]
pub struct Progres {
    pub octets_faits: u64,
    pub octets_total: u64,
    pub courant: String,
    pub preparation: bool,
}

/// Ce qu'une opération a réellement fait : sert au message et à Ctrl+Z.
pub struct Resultat {
    pub message: String,
    /// (source, arrivée) de chaque élément traité.
    pub paires: Vec<(PathBuf, PathBuf)>,
    pub deplacer: bool,
    /// Des fichiers existants ont été écrasés : l'annulation ne pourra pas les rendre.
    pub ecrasement: bool,
}

pub struct EnCours {
    pub id: u64,
    pub titre: String,
    pub progres: Arc<Mutex<Progres>>,
    pub arret: Arc<AtomicBool>,
}

pub struct Ops {
    tx: Sender<(u64, Resultat)>,
    rx: Receiver<(u64, Resultat)>,
    pub en_cours: Vec<EnCours>,
    prochain: u64,
}

impl Ops {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Ops { tx, rx, en_cours: Vec::new(), prochain: 1 }
    }

    pub fn lancer(&mut self, op: Op, ctx: &egui::Context) {
        let id = self.prochain;
        self.prochain += 1;
        let progres = Arc::new(Mutex::new(Progres { preparation: true, ..Default::default() }));
        let arret = Arc::new(AtomicBool::new(false));
        self.en_cours.push(EnCours { id, titre: op.titre(), progres: progres.clone(), arret: arret.clone() });
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = executer(op, &progres, &arret);
            let _ = tx.send((id, r));
            ctx.request_repaint();
        });
    }

    /// Opérations terminées depuis le dernier appel.
    pub fn termines(&mut self) -> Vec<Resultat> {
        let v: Vec<(u64, Resultat)> = self.rx.try_iter().collect();
        self.en_cours.retain(|e| !v.iter().any(|(id, _)| *id == e.id));
        v.into_iter().map(|(_, r)| r).collect()
    }
}

struct Contexte<'a> {
    progres: &'a Mutex<Progres>,
    arret: &'a AtomicBool,
    conflit: Conflit,
    ecrasement: bool,
}

fn annule() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::Interrupted, "annulé")
}

fn executer(op: Op, progres: &Mutex<Progres>, arret: &AtomicBool) -> Resultat {
    // Préparation : taille totale, pour une vraie barre de progression.
    let total: u64 = op.sources.iter().map(|s| taille_rec(s, arret)).sum();
    if let Ok(mut p) = progres.lock() {
        p.octets_total = total.max(1);
        p.preparation = false;
    }
    let mut cx = Contexte { progres, arret, conflit: op.conflit, ecrasement: false };
    let mut paires = Vec::new();
    let mut erreurs = Vec::new();
    let mut ignores = 0;
    for src in &op.sources {
        if arret.load(Ordering::Relaxed) {
            break;
        }
        let Some(nom) = src.file_name() else { continue };
        if op.dest.starts_with(src) {
            erreurs.push(trf("{nom} : impossible de le mettre dans lui-même", &[("nom", &nom.to_string_lossy())]));
            continue;
        }
        if op.deplacer && src.parent() == Some(op.dest.as_path()) {
            continue; // déjà là
        }
        let mut cible = op.dest.join(nom);
        if cible.exists() {
            match op.conflit {
                Conflit::Ignorer => {
                    ignores += 1;
                    avancer(&cx, taille_rec(src, arret));
                    continue;
                }
                Conflit::GarderLesDeux => cible = nom_libre(&cible),
                Conflit::Remplacer => {}
            }
        }
        let r = if op.deplacer { deplacer(src, &cible, &mut cx) } else { copier_rec(src, &cible, &mut cx) };
        match r {
            Ok(()) => paires.push((src.clone(), cible)),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => break,
            Err(e) => erreurs.push(trf("{nom} : {erreur}", &[("nom", &nom.to_string_lossy()), ("erreur", &e)])),
        }
    }
    let n = paires.len();
    let dest = op.dest.display();
    let mut message = if op.deplacer {
        trf("{n} élément(s) déplacé(s) vers {dest}", &[("n", &n), ("dest", &dest)])
    } else {
        trf("{n} élément(s) copié(s) vers {dest}", &[("n", &n), ("dest", &dest)])
    };
    if arret.load(Ordering::Relaxed) {
        message = trf("Annulé en cours de route : {message}", &[("message", &message)]);
    }
    if ignores > 0 {
        message.push_str(&format!(" · {}", trf("{n} ignoré(s) car déjà présent(s)", &[("n", &ignores)])));
    }
    if !erreurs.is_empty() {
        message.push_str(&format!(" · {}", trf("{n} erreur(s) : {liste}", &[("n", &erreurs.len()), ("liste", &erreurs.join(" ; "))])));
    }
    Resultat { message, paires, deplacer: op.deplacer, ecrasement: cx.ecrasement }
}

fn avancer(cx: &Contexte, octets: u64) {
    if let Ok(mut p) = cx.progres.lock() {
        p.octets_faits += octets;
    }
}

fn taille_rec(p: &Path, arret: &AtomicBool) -> u64 {
    if arret.load(Ordering::Relaxed) {
        return 0;
    }
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::read_dir(p).map(|d| d.flatten().map(|e| taille_rec(&e.path(), arret)).sum()).unwrap_or(0),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

/// « rapport.pdf » existe déjà → « rapport (2).pdf », « rapport (3).pdf »…
pub fn nom_libre(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let parent = p.parent().unwrap_or(Path::new(""));
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..)
        .map(|i| parent.join(format!("{stem} ({i}){ext}")))
        .find(|c| !c.exists())
        .expect("suite infinie")
}

fn deplacer(src: &Path, cible: &Path, cx: &mut Contexte) -> std::io::Result<()> {
    // Même disque : un simple renommage, instantané (il remplace un fichier existant).
    if !(cible.is_dir() && src.is_dir()) && std::fs::rename(src, cible).is_ok() {
        avancer(cx, taille_rec(cible, cx.arret));
        return Ok(());
    }
    copier_rec(src, cible, cx)?;
    if src.is_dir() { std::fs::remove_dir_all(src) } else { std::fs::remove_file(src) }
}

fn copier_rec(src: &Path, cible: &Path, cx: &mut Contexte) -> std::io::Result<()> {
    if cx.arret.load(Ordering::Relaxed) {
        return Err(annule());
    }
    if src.is_dir() {
        std::fs::create_dir_all(cible)?;
        for e in std::fs::read_dir(src)? {
            let e = e?;
            copier_rec(&e.path(), &cible.join(e.file_name()), cx)?;
        }
        Ok(())
    } else {
        if cible.exists() {
            // Conflit à l'intérieur d'un dossier fusionné.
            match cx.conflit {
                Conflit::Ignorer => {
                    avancer(cx, std::fs::metadata(src).map(|m| m.len()).unwrap_or(0));
                    return Ok(());
                }
                Conflit::GarderLesDeux => return copier_fichier(src, &nom_libre(cible), cx),
                Conflit::Remplacer => cx.ecrasement = true,
            }
        }
        copier_fichier(src, cible, cx)
    }
}

/// Copie par blocs de 1 Mo : la progression avance et l'annulation est prise en compte pendant un gros fichier.
fn copier_fichier(src: &Path, cible: &Path, cx: &mut Contexte) -> std::io::Result<()> {
    if let Ok(mut p) = cx.progres.lock() {
        p.courant = crate::fsmodel::nom_court(src);
    }
    let mut entree = std::fs::File::open(src)?;
    let meta = entree.metadata()?;
    let mut sortie = std::fs::File::create(cible)?;
    let mut tampon = vec![0u8; 1024 * 1024];
    loop {
        if cx.arret.load(Ordering::Relaxed) {
            drop(sortie);
            let _ = std::fs::remove_file(cible);
            return Err(annule());
        }
        let n = entree.read(&mut tampon)?;
        if n == 0 {
            break;
        }
        sortie.write_all(&tampon[..n])?;
        avancer(cx, n as u64);
    }
    if let Ok(m) = meta.modified() {
        let _ = sortie.set_modified(m);
    }
    if meta.permissions().readonly() {
        let _ = std::fs::set_permissions(cible, meta.permissions());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lancer(op: Op) -> Resultat {
        executer(op, &Mutex::new(Progres::default()), &AtomicBool::new(false))
    }

    #[test]
    fn copie_deplacement_et_conflits() {
        let base = std::env::temp_dir().join(format!("abysse-test-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        std::fs::create_dir_all(a.join("sous")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("sous").join("f.txt"), "nouveau").unwrap();
        let op = |deplacer, conflit, src: PathBuf, dest: &Path| Op { sources: vec![src], dest: dest.to_path_buf(), deplacer, conflit };

        let r = lancer(op(false, Conflit::GarderLesDeux, a.join("sous"), &b));
        assert!(b.join("sous").join("f.txt").exists());
        assert_eq!(r.paires.len(), 1);
        // La date de modification est conservée.
        let (m1, m2) = (std::fs::metadata(a.join("sous/f.txt")).unwrap().modified().unwrap(), std::fs::metadata(b.join("sous/f.txt")).unwrap().modified().unwrap());
        assert_eq!(m1, m2);

        lancer(op(false, Conflit::GarderLesDeux, a.join("sous"), &b));
        assert!(b.join("sous (2)").join("f.txt").exists(), "garder les deux : le doublon est renommé");

        std::fs::write(b.join("sous").join("f.txt"), "ancien").unwrap();
        let r = lancer(op(false, Conflit::Ignorer, a.join("sous"), &b));
        assert!(r.message.contains("ignoré"));
        assert_eq!(std::fs::read_to_string(b.join("sous/f.txt")).unwrap(), "ancien", "ignorer : l'existant reste");

        let r = lancer(op(false, Conflit::Remplacer, a.join("sous"), &b));
        assert_eq!(std::fs::read_to_string(b.join("sous/f.txt")).unwrap(), "nouveau", "remplacer : écrasé");
        assert!(r.ecrasement);

        lancer(op(true, Conflit::GarderLesDeux, b.join("sous (2)"), &a));
        assert!(a.join("sous (2)").exists() && !b.join("sous (2)").exists());

        let r = lancer(op(false, Conflit::GarderLesDeux, a.clone(), &a.join("sous")));
        assert!(r.message.contains("lui-même"));

        let op_conflit = Op { sources: vec![a.join("sous")], dest: b.clone(), deplacer: false, conflit: Conflit::Ignorer };
        assert_eq!(op_conflit.conflits(), vec![b.join("sous")]);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn annulation() {
        let base = std::env::temp_dir().join(format!("abysse-annul-{}", std::process::id()));
        std::fs::create_dir_all(base.join("dest")).unwrap();
        std::fs::write(base.join("gros.bin"), vec![0u8; 3 * 1024 * 1024]).unwrap();
        let arret = AtomicBool::new(true);
        let r = executer(
            Op { sources: vec![base.join("gros.bin")], dest: base.join("dest"), deplacer: false, conflit: Conflit::GarderLesDeux },
            &Mutex::new(Progres::default()),
            &arret,
        );
        assert!(r.message.starts_with("Annulé"));
        assert!(!base.join("dest").join("gros.bin").exists(), "pas de fichier à moitié copié");
        std::fs::remove_dir_all(base).unwrap();
    }
}
