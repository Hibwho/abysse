//! État d'un panneau : ses onglets, et pour chaque onglet le dossier, l'historique, la sélection et le filtre.

use crate::fsmodel::{lire_dossier, Entree};
use crate::recherche::Recherche;
use crate::i18n::trf;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

pub struct Onglet {
    pub chemin: PathBuf,
    pub entrees: Vec<Entree>,
    /// Indices (dans `entrees`) des lignes affichées, après filtre et fichiers cachés.
    pub vis: Vec<usize>,
    pub erreur: Option<String>,
    /// Position du curseur dans `vis`.
    pub curseur: usize,
    pub ancre: usize,
    pub selection: HashSet<PathBuf>,
    pub hist: Vec<PathBuf>,
    pub futur: Vec<PathBuf>,
    pub filtre: String,
    pub defiler: bool,
    /// Renommage en cours : élément, texte saisi, sélection du nom à faire au premier affichage.
    pub renommer: Option<(PathBuf, String, bool)>,
    pub frappe: (String, Instant),
    /// Recherche dans les sous-dossiers : tant qu'elle est là, la liste montre ses résultats.
    pub recherche: Option<Recherche>,
    mtime: Option<SystemTime>,
    controle: Instant,
}

impl Onglet {
    pub fn nouveau(chemin: PathBuf, caches: bool) -> Self {
        let mut o = Onglet {
            chemin,
            entrees: Vec::new(),
            vis: Vec::new(),
            erreur: None,
            curseur: 0,
            ancre: 0,
            selection: HashSet::new(),
            hist: Vec::new(),
            futur: Vec::new(),
            filtre: String::new(),
            defiler: true,
            renommer: None,
            frappe: (String::new(), Instant::now()),
            recherche: None,
            mtime: None,
            controle: Instant::now(),
        };
        o.recharger(caches);
        o
    }

    pub fn recharger(&mut self, caches: bool) {
        if self.recherche.is_some() {
            self.filtrer(caches);
            return;
        }
        let courant = self.courant().map(|e| e.chemin.clone());
        match lire_dossier(&self.chemin) {
            Ok(v) => {
                self.entrees = v;
                self.erreur = None;
            }
            Err(e) => {
                self.entrees.clear();
                self.erreur = Some(trf("Lecture impossible : {erreur}", &[("erreur", &e)]));
            }
        }
        self.mtime = std::fs::metadata(&self.chemin).and_then(|m| m.modified()).ok();
        self.filtrer(caches);
        if let Some(c) = courant {
            self.viser(&c);
        }
    }

    pub fn filtrer(&mut self, caches: bool) {
        // En recherche, les résultats correspondent déjà : le texte du filtre ne s'applique pas une seconde fois.
        let f = if self.recherche.is_some() { String::new() } else { self.filtre.to_lowercase() };
        self.vis = (0..self.entrees.len())
            .filter(|&i| {
                let e = &self.entrees[i];
                (caches || !e.cache) && (f.is_empty() || e.nom.to_lowercase().contains(&f))
            })
            .collect();
        let existants: HashSet<&PathBuf> = self.entrees.iter().map(|e| &e.chemin).collect();
        self.selection.retain(|p| existants.contains(p));
        self.curseur = self.curseur.min(self.vis.len().saturating_sub(1));
    }

    /// Place le curseur sur un élément s'il est affiché.
    pub fn viser(&mut self, p: &Path) {
        if let Some(i) = self.vis.iter().position(|&i| self.entrees[i].chemin == p) {
            self.curseur = i;
            self.ancre = i;
            self.defiler = true;
        }
    }

    fn changer(&mut self, chemin: PathBuf, caches: bool) {
        let ancien = std::mem::replace(&mut self.chemin, chemin);
        self.recherche = None;
        self.filtre.clear();
        self.selection.clear();
        self.renommer = None;
        self.curseur = 0;
        self.ancre = 0;
        self.recharger(caches);
        self.defiler = true;
        // En remontant, le curseur se pose sur le dossier d'où l'on vient.
        if ancien.parent() == Some(self.chemin.as_path()) {
            self.viser(&ancien);
        }
    }

    pub fn aller(&mut self, chemin: PathBuf, caches: bool) {
        if chemin == self.chemin {
            return;
        }
        self.hist.push(self.chemin.clone());
        self.futur.clear();
        self.changer(chemin, caches);
    }

    pub fn parent(&mut self, caches: bool) {
        if let Some(p) = self.chemin.parent().map(Path::to_path_buf) {
            self.aller(p, caches);
        }
    }

    pub fn precedent(&mut self, caches: bool) {
        if let Some(p) = self.hist.pop() {
            self.futur.push(self.chemin.clone());
            self.changer(p, caches);
        }
    }

    pub fn suivant(&mut self, caches: bool) {
        if let Some(p) = self.futur.pop() {
            self.hist.push(self.chemin.clone());
            self.changer(p, caches);
        }
    }

    pub fn courant(&self) -> Option<&Entree> {
        self.vis.get(self.curseur).map(|&i| &self.entrees[i])
    }

    /// Les éléments visés par une commande : la sélection, sinon l'élément sous le curseur.
    pub fn cibles(&self) -> Vec<PathBuf> {
        if self.selection.is_empty() {
            self.courant().map(|e| vec![e.chemin.clone()]).unwrap_or_default()
        } else {
            self.entrees.iter().filter(|e| self.selection.contains(&e.chemin)).map(|e| e.chemin.clone()).collect()
        }
    }

    pub fn deplacer_curseur(&mut self, delta: isize, etendre: bool) {
        if self.vis.is_empty() {
            return;
        }
        let max = self.vis.len() as isize - 1;
        self.curseur = (self.curseur as isize + delta).clamp(0, max) as usize;
        if etendre {
            self.selectionner_plage();
        } else {
            self.ancre = self.curseur;
        }
        self.defiler = true;
    }

    pub fn selectionner_plage(&mut self) {
        let (a, b) = (self.ancre.min(self.curseur), self.ancre.max(self.curseur));
        self.selection = (a..=b).filter_map(|i| self.vis.get(i)).map(|&i| self.entrees[i].chemin.clone()).collect();
    }

    pub fn basculer_selection(&mut self, i: usize) {
        if let Some(&j) = self.vis.get(i) {
            let p = self.entrees[j].chemin.clone();
            if !self.selection.remove(&p) {
                self.selection.insert(p);
            }
        }
    }

    /// Recherche par frappe : taper « cli » place le curseur sur le premier nom qui commence ainsi.
    pub fn frapper(&mut self, texte: &str) {
        if self.frappe.1.elapsed().as_millis() > 900 {
            self.frappe.0.clear();
        }
        self.frappe.0.push_str(&texte.to_lowercase());
        self.frappe.1 = Instant::now();
        let debut = self.frappe.0.clone();
        if let Some(i) = self.vis.iter().position(|&i| self.entrees[i].nom.to_lowercase().starts_with(&debut)) {
            self.curseur = i;
            self.ancre = i;
            self.defiler = true;
        }
    }

    /// Recharge si le dossier a changé sur le disque (vérifié une fois par seconde).
    pub fn surveiller(&mut self, caches: bool) {
        if self.recherche.is_some() {
            return;
        }
        if self.controle.elapsed().as_millis() < 1000 {
            return;
        }
        self.controle = Instant::now();
        let m = std::fs::metadata(&self.chemin).and_then(|m| m.modified()).ok();
        if m != self.mtime && self.renommer.is_none() {
            self.recharger(caches);
        }
    }

    /// Lance une recherche dans les sous-dossiers du dossier affiché.
    pub fn rechercher(&mut self, requete: &str, bruit: Vec<String>, caches: bool, ctx: &eframe::egui::Context) {
        self.entrees.clear();
        self.selection.clear();
        self.curseur = 0;
        self.recherche = Some(Recherche::lancer(self.chemin.clone(), requete, bruit, caches, ctx.clone()));
        self.filtrer(caches);
    }

    /// Ajoute les résultats arrivés depuis la dernière image.
    pub fn recevoir_recherche(&mut self, caches: bool) {
        if let Some(r) = &mut self.recherche {
            let nouveaux = r.recevoir();
            if !nouveaux.is_empty() {
                self.entrees.extend(nouveaux);
                self.filtrer(caches);
            }
        }
    }

    pub fn quitter_recherche(&mut self, caches: bool) {
        self.recherche = None;
        self.filtre.clear();
        self.recharger(caches);
    }

    pub fn titre(&self) -> String {
        crate::fsmodel::nom_court(&self.chemin)
    }
}

pub struct Panneau {
    pub onglets: Vec<Onglet>,
    pub actif: usize,
}

impl Panneau {
    pub fn new(chemins: Vec<PathBuf>, actif: usize, caches: bool) -> Self {
        let mut onglets: Vec<Onglet> = chemins.into_iter().filter(|p| p.is_dir()).map(|p| Onglet::nouveau(p, caches)).collect();
        if onglets.is_empty() {
            let defaut = crate::fsmodel::lecteurs().into_iter().next().unwrap_or_else(|| PathBuf::from("."));
            onglets.push(Onglet::nouveau(defaut, caches));
        }
        let actif = actif.min(onglets.len() - 1);
        Panneau { onglets, actif }
    }

    pub fn onglet(&mut self) -> &mut Onglet {
        &mut self.onglets[self.actif]
    }

    pub fn onglet_ref(&self) -> &Onglet {
        &self.onglets[self.actif]
    }
}
