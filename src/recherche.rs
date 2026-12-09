//! Recherche récursive en arrière-plan : les résultats arrivent par lots pendant le parcours.
//! Motif : un bout de nom (« devis »), ou un motif avec * et ? (« *.pdf », « devis-202?-* »).

use crate::fsmodel::{self, Entree};
use crate::i18n::{tr, trf};
use eframe::egui;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Instant;


enum Message {
    Trouves(Vec<Entree>, usize),
    Fini(usize),
}

pub struct Recherche {
    pub requete: String,
    pub racine: PathBuf,
    pub nb_resultats: usize,
    pub dossiers_parcourus: usize,
    pub fini: bool,
    rx: Receiver<Message>,
    arret: Arc<AtomicBool>,
}

impl Recherche {
    pub fn lancer(racine: PathBuf, requete: &str, bruit: Vec<String>, caches: bool, ctx: egui::Context) -> Self {
        let (tx, rx) = channel();
        let arret = Arc::new(AtomicBool::new(false));
        let (arret_fil, racine_fil, motif) = (arret.clone(), racine.clone(), Motif::new(requete));
        std::thread::spawn(move || {
            // Parcours en largeur : les résultats proches de la racine arrivent en premier.
            let mut file = VecDeque::from([racine_fil]);
            let mut lot = Vec::new();
            let max = crate::theme::recherche_max();
            let (mut dossiers, mut total, mut dernier_envoi) = (0usize, 0usize, Instant::now());
            while let Some(d) = file.pop_front() {
                if arret_fil.load(Ordering::Relaxed) {
                    return;
                }
                dossiers += 1;
                let Ok(rd) = std::fs::read_dir(&d) else { continue };
                for e in rd.flatten() {
                    let Ok(meta) = e.metadata() else { continue };
                    let nom = e.file_name().to_string_lossy().into_owned();
                    let ent = fsmodel::entree_meta(e.path(), nom.clone(), &meta);
                    if !caches && ent.cache {
                        continue;
                    }
                    if motif.correspond(&nom) {
                        lot.push(ent);
                        total += 1;
                    }
                    // On ne suit pas les liens (jonctions) pour ne pas tourner en rond, ni les dossiers « bruit ».
                    if meta.is_dir() && !meta.file_type().is_symlink() && !bruit.iter().any(|b| b == &nom) {
                        file.push_back(e.path());
                    }
                }
                if !lot.is_empty() && (lot.len() >= 200 || dernier_envoi.elapsed().as_millis() > 100) {
                    if tx.send(Message::Trouves(std::mem::take(&mut lot), dossiers)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                    dernier_envoi = Instant::now();
                }
                if total >= max {
                    break;
                }
            }
            let _ = tx.send(Message::Trouves(lot, dossiers));
            let _ = tx.send(Message::Fini(dossiers));
            ctx.request_repaint();
        });
        Recherche { requete: requete.to_string(), racine, nb_resultats: 0, dossiers_parcourus: 0, fini: false, rx, arret }
    }

    /// Les nouveaux résultats depuis le dernier appel.
    pub fn recevoir(&mut self) -> Vec<Entree> {
        let mut nouveaux = Vec::new();
        for m in self.rx.try_iter() {
            match m {
                Message::Trouves(v, d) => {
                    self.dossiers_parcourus = d;
                    self.nb_resultats += v.len();
                    nouveaux.extend(v);
                }
                Message::Fini(d) => {
                    self.dossiers_parcourus = d;
                    self.fini = true;
                }
            }
        }
        nouveaux
    }

    pub fn arreter(&self) {
        self.arret.store(true, Ordering::Relaxed);
    }

    pub fn resume(&self) -> String {
        let etat = if self.fini {
            if self.nb_resultats >= crate::theme::recherche_max() { tr("limite atteinte, affine la recherche") } else { tr("terminé") }
        } else {
            tr("en cours…")
        };
        trf(
            "« {requete} » dans {racine} : {n} résultat(s), {dossiers} dossier(s) parcouru(s), {etat}",
            &[("requete", &self.requete), ("racine", &self.racine.display()), ("n", &self.nb_resultats), ("dossiers", &self.dossiers_parcourus), ("etat", &etat)],
        )
    }
}

impl Drop for Recherche {
    fn drop(&mut self) {
        self.arreter();
    }
}

struct Motif {
    texte: Vec<char>,
    joker: bool,
}

impl Motif {
    fn new(requete: &str) -> Self {
        let t = requete.trim().to_lowercase();
        Motif { joker: t.contains('*') || t.contains('?'), texte: t.chars().collect() }
    }

    fn correspond(&self, nom: &str) -> bool {
        let nom: Vec<char> = nom.to_lowercase().chars().collect();
        if self.joker {
            joker(&self.texte, &nom)
        } else {
            nom.windows(self.texte.len().max(1)).any(|w| w == self.texte.as_slice()) || self.texte.is_empty()
        }
    }
}

/// Correspondance avec * (n'importe quelle suite) et ? (un caractère), sur le nom entier.
fn joker(motif: &[char], nom: &[char]) -> bool {
    let (mut m, mut n) = (0, 0);
    let (mut etoile, mut reprise) = (None, 0);
    while n < nom.len() {
        if m < motif.len() && (motif[m] == '?' || motif[m] == nom[n]) {
            m += 1;
            n += 1;
        } else if m < motif.len() && motif[m] == '*' {
            etoile = Some(m);
            reprise = n;
            m += 1;
        } else if let Some(e) = etoile {
            m = e + 1;
            reprise += 1;
            n = reprise;
        } else {
            return false;
        }
    }
    while m < motif.len() && motif[m] == '*' {
        m += 1;
    }
    m == motif.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motifs() {
        let m = |r: &str, n: &str| Motif::new(r).correspond(n);
        assert!(m("devis", "Devis-exemple-2026-007.pdf"));
        assert!(!m("facture", "Devis.pdf"));
        assert!(m("*.pdf", "Devis.PDF"));
        assert!(!m("*.pdf", "notes.md"));
        assert!(m("devis-202?-*", "devis-2026-La-Source.pdf"));
        assert!(!m("devis-202?-*", "devis-26.pdf"));
    }

    #[test]
    fn recherche_reelle() {
        let base = std::env::temp_dir().join(format!("abysse-recherche-{}", std::process::id()));
        std::fs::create_dir_all(base.join("a").join("b")).unwrap();
        std::fs::create_dir_all(base.join("node_modules")).unwrap();
        std::fs::write(base.join("a").join("b").join("Devis-1.pdf"), "x").unwrap();
        std::fs::write(base.join("a").join("notes.md"), "x").unwrap();
        std::fs::write(base.join("node_modules").join("devis.js"), "x").unwrap();
        let ctx = egui::Context::default();
        let mut r = Recherche::lancer(base.clone(), "devis", vec!["node_modules".into()], true, ctx);
        let mut trouves = Vec::new();
        let debut = Instant::now();
        while !r.fini && debut.elapsed().as_secs() < 5 {
            trouves.extend(r.recevoir());
            std::thread::yield_now();
        }
        trouves.extend(r.recevoir());
        assert_eq!(trouves.len(), 1, "le fichier dans node_modules (bruit) est ignoré");
        assert_eq!(trouves[0].nom, "Devis-1.pdf");
        std::fs::remove_dir_all(base).unwrap();
    }
}
