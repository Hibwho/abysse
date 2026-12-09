//! Prototype de la vue zoom : un plan zoomable sans limite où chaque dossier est une tuile.
//! - Grille, même taille pour tous les éléments d'un dossier (stable, ordre de lecture).
//! - Dossiers lus à la demande, sur un fil à part, quand leur tuile devient assez grande.
//! - Seul le visible est dessiné ; les noms n'apparaissent que sur les tuiles assez grandes.
//! - Fichiers regroupés par type ; ancienneté en couleur (liseré + « 3 J »).

use crate::fsmodel::{self, Entree, Famille};
use crate::i18n::{tr, trf};
use crate::recherche::Recherche;
use crate::shell::Vignettes;
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Sense, Stroke};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::SystemTime;

type R = [f64; 4]; // x, y, largeur, hauteur dans le monde
/// Clic simple en attente : instant, tuile visée (monde), dossier ?, chemin, page de PDF.
type ClicEnAttente = (f64, R, bool, Option<PathBuf>, Option<u32>);
const MONDE: R = [0.0, 0.0, 1600.0, 1000.0];

#[derive(Clone, Copy, PartialEq)]
struct Cam {
    cx: f64,
    cy: f64,
    k: f64,
}

enum Etat {
    EnCours,
    Pret(Arc<Vec<Entree>>),
    Erreur,
}

struct Hit {
    ecran: Rect,
    monde: R,
    chemin: Option<PathBuf>,
    dossier: bool,
    /// Page d'un PDF exploré.
    page: Option<u32>,
    texte: String,
}

pub enum Sortie {
    Rien,
    /// Ouvrir ce dossier dans le panneau actif et quitter la vue zoom.
    Ouvrir(PathBuf),
    OuvrirFichier(PathBuf),
    /// Ctrl+glisser une tuile : glisser-déposer Windows avec ce fichier ou dossier.
    Glisser(PathBuf),
}

pub struct Zoom {
    pub racine: PathBuf,
    cam: Cam,
    cible: Cam,
    pile: Vec<Cam>,
    cache: HashMap<PathBuf, Etat>,
    tx: Sender<PathBuf>,
    rx: Receiver<(PathBuf, Result<Vec<Entree>, String>)>,
    hits: Vec<Hit>,
    init: bool,
    bruit: Vec<String>,
    caches: bool,
    /// Miniatures Windows des fichiers : demandées quand la tuile devient grande, gardées en cache.
    vignettes: Vignettes,
    /// Par fichier : la résolution reçue (256 à 2 048 px) et la miniature (None si Windows n'en a pas).
    textures: HashMap<(PathBuf, u32), (i32, Option<egui::TextureHandle>)>,
    demandes: HashSet<(PathBuf, u32, i32)>,
    /// Nombre de pages des PDF déjà ouverts par le moteur.
    pages: HashMap<PathBuf, u32>,
    /// Fichiers « explorés » (clic simple) : un PDF y étale toutes ses pages.
    explores: HashSet<PathBuf>,
    /// Dernière tuile cliquée : le double-clic vise celle-là, même si la vue a bougé entre les deux clics.
    dernier_clic: Option<(PathBuf, bool)>,
    /// Clic simple en attente (instant, tuile visée) : il n'agit que si aucun second clic ne suit.
    clic_en_attente: Option<ClicEnAttente>,
    /// Surveillance du disque : un dossier qui change est relu (son ancien contenu reste affiché en attendant).
    _surveillant: Option<notify::RecommendedWatcher>,
    rx_fs: Receiver<PathBuf>,
    recherche: Option<Recherche>,
    /// Résultats de la recherche, et tous leurs dossiers parents (pour guider jusqu'à eux).
    trouves: HashSet<PathBuf>,
    ancetres: HashSet<PathBuf>,
}

impl Zoom {
    pub fn new(racine: PathBuf, ctx: &egui::Context, bruit: Vec<String>, caches: bool) -> Self {
        let vignettes = Vignettes::new(ctx.clone());
        let (tx_fs, rx_fs) = channel::<PathBuf>();
        let surveillant = {
            use notify::Watcher;
            let ctx_fs = ctx.clone();
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                if let Ok(ev) = res {
                    for p in ev.paths {
                        if let Some(parent) = p.parent() {
                            let _ = tx_fs.send(parent.to_path_buf());
                        }
                        let _ = tx_fs.send(p);
                    }
                    ctx_fs.request_repaint_after(std::time::Duration::from_millis(200));
                }
            })
            .ok()
            .and_then(|mut w| w.watch(&racine, notify::RecursiveMode::Recursive).ok().map(|_| w))
        };
        let (tx, rx_req) = channel::<PathBuf>();
        let (tx_res, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for p in rx_req {
                let r = fsmodel::lire_dossier(&p).map_err(|e| e.to_string());
                if tx_res.send((p, r)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        let cam = Cam { cx: MONDE[2] / 2.0, cy: MONDE[3] / 2.0, k: 1.0 };
        Zoom { racine, cam, cible: cam, pile: Vec::new(), cache: HashMap::new(), tx, rx, hits: Vec::new(), init: false, bruit, caches, vignettes, textures: HashMap::new(), demandes: HashSet::new(), pages: HashMap::new(), explores: HashSet::new(), dernier_clic: None, clic_en_attente: None, _surveillant: surveillant, rx_fs, recherche: None, trouves: HashSet::new(), ancetres: HashSet::new() }
    }

    fn cadrer(m: R, vue: Rect, marge: f64) -> Cam {
        let k = (vue.width() as f64 / m[2]).min(vue.height() as f64 / m[3]) * marge;
        Cam { cx: m[0] + m[2] / 2.0, cy: m[1] + m[3] / 2.0, k }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) -> Sortie {
        for (p, r) in self.rx.try_iter() {
            self.cache.insert(p, r.map(|v| Etat::Pret(Arc::new(v))).unwrap_or(Etat::Erreur));
        }
        // Le disque a changé : on relit les dossiers concernés et on oublie les miniatures des fichiers modifiés.
        let changes: HashSet<PathBuf> = self.rx_fs.try_iter().collect();
        if !changes.is_empty() {
            for p in &changes {
                if matches!(self.cache.get(p), Some(Etat::Pret(_))) {
                    let _ = self.tx.send(p.clone());
                }
                self.pages.remove(p);
            }
            self.textures.retain(|(p, _), _| !changes.contains(p));
            self.demandes.retain(|(p, _, _)| !changes.contains(p));
        }
        // Résultats de recherche arrivés : on note aussi leurs dossiers parents.
        if let Some(r) = &mut self.recherche {
            for e in r.recevoir() {
                let mut d = e.chemin.parent();
                while let Some(dossier) = d {
                    if !self.ancetres.insert(dossier.to_path_buf()) || dossier == self.racine {
                        break;
                    }
                    d = dossier.parent();
                }
                self.trouves.insert(e.chemin);
            }
        }
        for (p, page, niveau, img) in self.vignettes.recues() {
            if let Some(i) = &img {
                if i.pages > 0 {
                    self.pages.insert(p.clone(), i.pages);
                }
            }
            let t = img.map(|i| {
                ui.ctx().load_texture(format!("zoom:{}:{page}:{niveau}", p.display()), egui::ColorImage::from_rgba_unmultiplied([i.l, i.h], &i.px), egui::TextureOptions::LINEAR)
            });
            // On garde la meilleure version reçue ; un échec en grand n'efface pas une miniature déjà là.
            let cle = (p, page);
            let garder = match self.textures.get(&cle) {
                Some((n, Some(_))) => t.is_some() && niveau > *n,
                _ => true,
            };
            if garder {
                self.textures.insert(cle, (niveau, t));
            }
        }
        // Budget mémoire des miniatures : au-delà de 600 Mo (une page en 2 048 px pèse jusqu'à 16 Mo), on repart de zéro.
        let octets: usize = self.textures.values().filter_map(|(_, t)| t.as_ref()).map(|t| t.size()[0] * t.size()[1] * 4).sum();
        if octets > theme::zoom().cache_miniatures_mo * 1024 * 1024 {
            self.textures.clear();
            self.demandes.clear();
        }
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let vue = resp.rect;
        if !self.init {
            self.cam = Self::cadrer(MONDE, vue, 0.97);
            self.cible = self.cam;
            self.init = true;
        }

        // Molette : zoom autour du pointeur. Glisser : se déplacer.
        let (defil, pince, dt) = ui.input(|i| (i.raw_scroll_delta.y, i.zoom_delta(), i.stable_dt.min(0.05)));
        if let Some(pos) = resp.hover_pos() {
            let f = (defil as f64 * 0.0025).exp() * pince as f64;
            if (f - 1.0).abs() > 1e-6 {
                let k = (self.cible.k * f).clamp(Self::cadrer(MONDE, vue, 0.5).k, 1e9);
                let (dx, dy) = ((pos.x - vue.center().x) as f64, (pos.y - vue.center().y) as f64);
                let (wx, wy) = (dx / self.cible.k + self.cible.cx, dy / self.cible.k + self.cible.cy);
                self.cible = Cam { cx: wx - dx / k, cy: wy - dy / k, k };
            }
        }
        let ctrl = ui.input(|i| i.modifiers.command);
        if resp.drag_started() && ctrl {
            if let Some(c) = resp.interact_pointer_pos().and_then(|pos| self.hit_cliquable(pos)).and_then(|h| h.chemin.clone()) {
                return Sortie::Glisser(c);
            }
        }
        if resp.dragged() && !ctrl {
            let d = resp.drag_delta();
            let k = self.cam.k;
            for c in [&mut self.cam, &mut self.cible] {
                c.cx -= d.x as f64 / k;
                c.cy -= d.y as f64 / k;
            }
        }
        // La caméra glisse vers sa cible (zoom en échelle logarithmique).
        let a = 1.0 - (-(dt as f64) * 9.0).exp();
        let bouge = (self.cible.k / self.cam.k).ln().abs() > 1e-3
            || (self.cible.cx - self.cam.cx).abs() * self.cam.k > 0.3
            || (self.cible.cy - self.cam.cy).abs() * self.cam.k > 0.3;
        if bouge {
            self.cam.k = (self.cam.k.ln() + (self.cible.k.ln() - self.cam.k.ln()) * a).exp();
            self.cam.cx += (self.cible.cx - self.cam.cx) * a;
            self.cam.cy += (self.cible.cy - self.cam.cy) * a;
            ui.ctx().request_repaint();
        } else {
            self.cam = self.cible;
        }

        // Dessin
        painter.rect_filled(vue, 0.0, theme::pal().fond_zoom);
        let mut p = Peintre {
            p: &painter,
            cam: self.cam,
            centre: vue.center(),
            vue,
            cache: &self.cache,
            charger: Vec::new(),
            hits: Vec::new(),
            bruit: &self.bruit,
            caches: self.caches,
            textures: &self.textures,
            trouves: &self.trouves,
            ancetres: &self.ancetres,
            recherche_active: self.recherche.is_some(),
            selection: self.clic_en_attente.as_ref().and_then(|c| c.3.clone()).or_else(|| self.dernier_clic.as_ref().map(|c| c.0.clone())),
            pages: &self.pages,
            explores: &self.explores,
            vouloir: Vec::new(),
        };
        let modif = std::fs::metadata(&self.racine).and_then(|m| m.modified()).ok();
        p.dossier(&self.racine.clone(), &self.racine.display().to_string(), modif, MONDE, 0, false, true);
        let (charger, hits, vouloir) = (p.charger, p.hits, p.vouloir);
        // Au plus 12 nouvelles miniatures par image, pour ne pas noyer le fil de Windows en zoomant vite.
        for (v, page, niveau) in vouloir.into_iter().take(theme::zoom().miniatures_par_image) {
            if self.demandes.insert((v.clone(), page, niveau)) {
                self.vignettes.demander_page(&v, page, niveau);
            }
        }
        self.hits = hits;
        for c in charger {
            if !self.cache.contains_key(&c) {
                self.cache.insert(c.clone(), Etat::EnCours);
                let _ = self.tx.send(c);
            }
        }

        // Clic : explorer (zoom doux sur la tuile ; un PDF y étale ses pages). Double-clic sur un fichier : l'ouvrir.
        // Échap : revenir.
        let mut sortie = Sortie::Rien;
        // Un clic simple attend 0,3 s avant d'agir : si un second clic arrive, c'est un double-clic,
        // qui ouvre le fichier du premier clic (sinon le zoom déplacerait la tuile sous la souris entre les deux clics).
        let maintenant = ui.input(|i| i.time);
        if resp.double_clicked() {
            let cible = self.clic_en_attente.take().map(|c| (c.3, c.2)).or_else(|| self.dernier_clic.clone().map(|(p, d)| (Some(p), d)));
            if let Some((Some(c), false)) = cible {
                sortie = Sortie::OuvrirFichier(c);
            }
        } else if resp.clicked() {
            if let Some(h) = resp.interact_pointer_pos().and_then(|pos| self.hit_cliquable(pos)) {
                self.clic_en_attente = Some((maintenant, h.monde, h.dossier, h.chemin.clone(), h.page));
            }
        }
        if let Some((t, monde, dossier, chemin, page)) = self.clic_en_attente.clone() {
            if maintenant - t >= theme::zoom().delai_double_clic {
                self.clic_en_attente = None;
                if let Some(c) = &chemin {
                    if !dossier && page.is_none() {
                        self.explores.insert(c.clone());
                    }
                }
                self.dernier_clic = chemin.map(|c| (c, dossier));
                self.pile.push(self.cible);
                self.cible = Self::cadrer(monde, vue, if dossier { 0.96 } else { 0.92 });
                ui.ctx().request_repaint();
            } else {
                ui.ctx().request_repaint();
            }
        }
        // Clic droit sur un PDF déplié (ou sur une de ses pages) : il revient à l'aperçu de sa première page.
        if resp.secondary_clicked() {
            let vise = resp.interact_pointer_pos().and_then(|pos| self.hit(pos)).filter(|h| !h.dossier).and_then(|h| h.chemin.clone());
            if let Some(c) = vise {
                self.explores.remove(&c);
            }
        }
        let (echap, entree) = ui.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Enter)));
        if echap {
            self.cible = self.pile.pop().unwrap_or_else(|| {
                let mut c = self.cible;
                c.k = (c.k * 0.5).max(Self::cadrer(MONDE, vue, 0.97).k);
                c
            });
        }
        let focus = self.focus(vue);
        if entree {
            let vise = resp.hover_pos().and_then(|pos| self.hit(pos)).filter(|h| h.chemin.is_some());
            match vise {
                Some(h) if !h.dossier => sortie = Sortie::OuvrirFichier(h.chemin.clone().unwrap()),
                Some(h) => sortie = Sortie::Ouvrir(h.chemin.clone().unwrap()),
                None => sortie = Sortie::Ouvrir(focus.clone()),
            }
        }

        // Mini-carte en bas à droite : le dossier racine en petit, et le cadre de la partie visible.
        // Un clic ou un glisser dessus déplace la vue.
        let carte = Rect::from_min_size(vue.right_bottom() - vec2(262.0, 177.0), vec2(250.0, 165.0));
        let rep_carte = ui.interact(carte, ui.id().with("mini_carte"), Sense::click_and_drag());
        painter.rect_filled(carte, 6.0, Color32::from_rgba_unmultiplied(8, 10, 13, 235));
        painter.rect_stroke(carte, 6.0, Stroke::new(1.0_f32, theme::pal().bord));
        let dedans = carte.shrink(6.0);
        let s = (dedans.width() as f64 / MONDE[2]).min(dedans.height() as f64 / MONDE[3]);
        let o = dedans.center() - vec2((MONDE[2] * s) as f32 / 2.0, (MONDE[3] * s) as f32 / 2.0);
        let vers_carte = |m: R| Rect::from_min_size(pos2(o.x + (m[0] * s) as f32, o.y + (m[1] * s) as f32), vec2((m[2] * s) as f32, (m[3] * s) as f32));
        {
            let pc = painter.with_clip_rect(dedans);
            pc.rect_filled(vers_carte(MONDE), 2.0, theme::pal().fonds[0]);
            if let Some(Etat::Pret(v)) = self.cache.get(&self.racine) {
                let noeuds = enfants(v, self.caches);
                let inner = interieur(MONDE);
                let ecart = inner[2].min(inner[3]) * 0.012;
                for (n, m) in noeuds.iter().zip(grille(noeuds.len(), inner, ecart)) {
                    let r = vers_carte(m);
                    let (nom, coul) = match n {
                        Noeud::Dossier(e) => (e.nom.as_str(), fsmodel::couleur_age(e.modif).gamma_multiply(0.5)),
                        Noeud::Fichier(e) => (e.nom.as_str(), e.famille.couleur().gamma_multiply(0.5)),
                        Noeud::Groupe { nom, couleur, .. } => (nom.as_str(), couleur.gamma_multiply(0.4)),
                    };
                    pc.rect_filled(r.shrink(0.5), 1.5, coul);
                    if r.width() > 30.0 && r.height() > 12.0 {
                        let g = tronque(&pc, nom, FontId::proportional(9.5), Color32::WHITE, r.width() - 4.0);
                        pc.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
                    }
                }
            }
            let k = self.cam.k;
            let visible = [
                self.cam.cx - vue.width() as f64 / 2.0 / k,
                self.cam.cy - vue.height() as f64 / 2.0 / k,
                vue.width() as f64 / k,
                vue.height() as f64 / k,
            ];
            let rv = vers_carte(visible);
            let or = theme::pal().accent;
            if rv.width() < 6.0 && rv.height() < 6.0 {
                pc.circle_stroke(rv.center(), 5.0, Stroke::new(1.5_f32, or));
            } else {
                pc.rect_stroke(rv, 1.0, Stroke::new(1.5_f32, or));
            }
        }
        if rep_carte.clicked() || rep_carte.dragged() {
            if let Some(pos) = rep_carte.interact_pointer_pos() {
                let (wx, wy) = ((pos.x - o.x) as f64 / s, (pos.y - o.y) as f64 / s);
                self.cible.cx = wx;
                self.cible.cy = wy;
                if rep_carte.dragged() {
                    self.cam.cx = wx;
                    self.cam.cy = wy;
                }
                ui.ctx().request_repaint();
            }
        }

        if let Some(r) = self.resume_recherche() {
            bulle(&painter, vue.right_top() + vec2(-10.0, 10.0), Align2::RIGHT_TOP, &r, theme::pal().trouve);
        }

        // Fil d'Ariane (dossier au centre de l'écran) et infos de la tuile survolée.
        bulle(&painter, vue.left_top() + vec2(10.0, 10.0), Align2::LEFT_TOP, &focus.display().to_string(), Color32::WHITE);
        if let Some(h) = resp.hover_pos().and_then(|pos| self.hit(pos)) {
            bulle(&painter, vue.left_bottom() + vec2(10.0, -10.0), Align2::LEFT_BOTTOM, &h.texte, Color32::from_gray(200));
        }
        sortie
    }

    /// Lance (ou efface, si le texte est vide) une recherche dans tout le dossier racine du zoom.
    pub fn rechercher(&mut self, requete: &str, ctx: &egui::Context) {
        self.trouves.clear();
        self.ancetres.clear();
        self.recherche = if requete.trim().is_empty() {
            None
        } else {
            self.ancetres.insert(self.racine.clone());
            Some(Recherche::lancer(self.racine.clone(), requete, self.bruit.clone(), self.caches, ctx.clone()))
        };
    }

    pub fn resume_recherche(&self) -> Option<String> {
        self.recherche.as_ref().map(|r| r.resume())
    }

    /// Le dossier sous un point de l'écran (pour y déposer des fichiers).
    pub fn dossier_sous(&self, pos: Pos2) -> Option<PathBuf> {
        self.hits.iter().rev().find(|h| h.dossier && h.ecran.contains(pos)).and_then(|h| h.chemin.clone())
    }

    /// Où coller : le dossier sélectionné, le dossier du fichier sélectionné, sinon la racine du zoom.
    pub fn dossier_cible(&self) -> PathBuf {
        match self.selection() {
            Some(p) if p.is_dir() => p,
            Some(p) => p.parent().map(Path::to_path_buf).unwrap_or_else(|| self.racine.clone()),
            None => self.racine.clone(),
        }
    }

    /// L'élément sélectionné par le dernier clic (fichier ou dossier).
    pub fn selection(&self) -> Option<PathBuf> {
        self.clic_en_attente.as_ref().and_then(|c| c.3.clone()).or_else(|| self.dernier_clic.as_ref().map(|c| c.0.clone()))
    }

    /// Oublie le contenu d'un dossier (après une suppression, un renommage…) pour le relire.
    pub fn invalider(&mut self, dossier: &Path) {
        self.cache.remove(dossier);
    }

    /// La tuile la plus profonde sous un point de l'écran.
    fn hit(&self, pos: Pos2) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.ecran.contains(pos))
    }

    /// Pour un clic : la tuile la plus profonde qui soit assez grande pour avoir été visée exprès
    /// (sinon un clic sur un dossier tomberait sur un de ses minuscules fichiers).
    fn hit_cliquable(&self, pos: Pos2) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.ecran.contains(pos) && h.ecran.width().min(h.ecran.height()) >= 30.0)
    }

    /// Le dossier le plus profond qui contient le centre de l'écran et en occupe l'essentiel.
    fn focus(&self, vue: Rect) -> PathBuf {
        self.hits
            .iter()
            .filter(|h| h.dossier && h.ecran.contains(vue.center()) && h.ecran.width() > vue.width() * 0.45 && h.ecran.height() > vue.height() * 0.45)
            .filter_map(|h| h.chemin.clone())
            .next_back()
            .unwrap_or_else(|| self.racine.clone())
    }
}

enum Noeud<'a> {
    Dossier(&'a Entree),
    Fichier(&'a Entree),
    Groupe { nom: String, couleur: Color32, enfants: Vec<Noeud<'a>>, modif: Option<SystemTime> },
}

/// Dossiers d'abord ; fichiers regroupés par type, dans une tuile « Fichiers » s'il y a aussi des dossiers.
fn enfants(v: &[Entree], caches: bool) -> Vec<Noeud<'_>> {
    let vis: Vec<&Entree> = v.iter().filter(|e| caches || !e.cache).collect();
    let mut r: Vec<Noeud> = vis.iter().filter(|e| e.dossier).map(|e| Noeud::Dossier(e)).collect();
    let fichiers: Vec<&Entree> = vis.iter().filter(|e| !e.dossier).copied().collect();
    if fichiers.is_empty() {
        return r;
    }
    let groupes = par_famille(&fichiers);
    if r.is_empty() {
        return groupes;
    }
    let modif = fichiers.iter().filter_map(|e| e.modif).max();
    r.push(Noeud::Groupe { nom: tr("Fichiers"), couleur: theme::pal().texte_doux, enfants: groupes, modif });
    r
}

fn par_famille<'a>(f: &[&'a Entree]) -> Vec<Noeud<'a>> {
    let mut g: BTreeMap<Famille, Vec<&'a Entree>> = BTreeMap::new();
    for e in f {
        g.entry(e.famille).or_default().push(e);
    }
    if g.len() < 2 {
        return f.iter().map(|e| Noeud::Fichier(e)).collect();
    }
    let mut v: Vec<(Famille, Vec<&Entree>)> = g.into_iter().collect();
    v.sort_by_key(|b| std::cmp::Reverse(b.1.len()));
    v.into_iter()
        .map(|(fam, es)| Noeud::Groupe {
            nom: fam.nom_affiche(),
            couleur: fam.couleur(),
            modif: es.iter().filter_map(|e| e.modif).max(),
            enfants: es.into_iter().map(Noeud::Fichier).collect(),
        })
        .collect()
}

/// Grille de n cases égales : on choisit le nombre de colonnes qui donne les cases les plus grandes,
/// proches d'un format 3:2.
fn grille(n: usize, r: R, ecart: f64) -> Vec<R> {
    grille_format(n, r, ecart, theme::zoom().format_tuile)
}

/// Même chose avec un format de case visé (largeur / hauteur) : 1,5 pour les tuiles, 0,71 pour des pages A4.
fn grille_format(n: usize, r: R, ecart: f64, format: f64) -> Vec<R> {
    if n == 0 || r[2] <= 0.0 || r[3] <= 0.0 {
        return Vec::new();
    }
    let mesure = |cols: usize| {
        let lignes = n.div_ceil(cols);
        let cl = (r[2] - ecart * (cols - 1) as f64) / cols as f64;
        let ch = (r[3] - ecart * (lignes - 1) as f64) / lignes as f64;
        (cl, ch)
    };
    let cols = (1..=n)
        .map(|c| (c, mesure(c)))
        .filter(|(_, (cl, ch))| *cl > 0.0 && *ch > 0.0)
        .max_by(|a, b| {
            let s = |(cl, ch): (f64, f64)| cl.min(ch * format);
            s(a.1).total_cmp(&s(b.1))
        })
        .map(|(c, _)| c)
        .unwrap_or(1);
    let (cl, ch) = mesure(cols);
    (0..n)
        .map(|i| {
            let (c, l) = ((i % cols) as f64, (i / cols) as f64);
            [r[0] + c * (cl + ecart), r[1] + l * (ch + ecart), cl, ch]
        })
        .collect()
}

/// L'en-tête d'une tuile est-il assez grand pour être lu ?
fn lisible(r: Rect, tete_px: f32) -> bool {
    tete_px >= 13.0 && r.width() > 40.0
}

fn tete(m: R) -> f64 {
    (m[3] * 0.16).min(m[2].min(m[3]) * 0.1)
}

fn interieur(m: R) -> R {
    let t = tete(m);
    let pad = m[2].min(m[3]) * 0.02;
    [m[0] + pad, m[1] + t, m[2] - 2.0 * pad, m[3] - t - pad]
}

struct Peintre<'a> {
    p: &'a Painter,
    cam: Cam,
    centre: Pos2,
    vue: Rect,
    cache: &'a HashMap<PathBuf, Etat>,
    charger: Vec<PathBuf>,
    hits: Vec<Hit>,
    bruit: &'a [String],
    caches: bool,
    textures: &'a HashMap<(PathBuf, u32), (i32, Option<egui::TextureHandle>)>,
    trouves: &'a HashSet<PathBuf>,
    ancetres: &'a HashSet<PathBuf>,
    recherche_active: bool,
    selection: Option<PathBuf>,
    pages: &'a HashMap<PathBuf, u32>,
    explores: &'a HashSet<PathBuf>,
    vouloir: Vec<(PathBuf, u32, i32)>,
}

impl Peintre<'_> {
    fn ecran(&self, m: R) -> Rect {
        let x = ((m[0] - self.cam.cx) * self.cam.k) as f32 + self.centre.x;
        let y = ((m[1] - self.cam.cy) * self.cam.k) as f32 + self.centre.y;
        Rect::from_min_size(pos2(x, y), vec2((m[2] * self.cam.k) as f32, (m[3] * self.cam.k) as f32))
    }

    fn visible(&self, r: Rect) -> bool {
        r.intersects(self.vue) && r.width() >= 1.0 && r.height() >= 1.0
    }

    fn contenu(&mut self, noeuds: &[Noeud], m: R, prof: usize, permis: bool) {
        let inner = interieur(m);
        let ecart = inner[2].min(inner[3]) * 0.012;
        for (n, r) in noeuds.iter().zip(grille(noeuds.len(), inner, ecart)) {
            self.noeud(n, r, prof + 1, permis);
        }
    }

    /// `permis` : le parent a un en-tête lisible, donc cette tuile peut afficher son nom.
    fn noeud(&mut self, n: &Noeud, m: R, prof: usize, permis: bool) {
        match n {
            Noeud::Dossier(e) => {
                let attenue = self.bruit.iter().any(|b| b == &e.nom);
                self.dossier(&e.chemin, &e.nom, e.modif, m, prof, attenue, permis)
            }
            Noeud::Fichier(e) => self.fichier(e, m, permis),
            Noeud::Groupe { nom, couleur, enfants, modif } => {
                let r = self.ecran(m);
                if !self.visible(r) {
                    return;
                }
                self.p.rect_filled(r, 3.0, theme::pal().groupe);
                self.p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, theme::pal().bord));
                self.hits.push(Hit { ecran: r, monde: m, chemin: None, dossier: false, page: None, texte: trf("{nom} · {n} élément(s)", &[("nom", nom), ("n", &enfants.len())]) });
                let tete_px = (tete(m) * self.cam.k) as f32;
                if r.width().min(r.height()) >= theme::zoom().seuil_contenu_px {
                    self.contenu(enfants, m, prof, lisible(r, tete_px));
                }
                self.libelle(r, tete_px, nom, *modif, *couleur, permis);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dossier(&mut self, chemin: &Path, nom: &str, modif: Option<SystemTime>, m: R, prof: usize, attenue: bool, permis: bool) {
        let r = self.ecran(m);
        if !self.visible(r) {
            return;
        }
        let fond = theme::pal().fonds[prof.min(5)];
        self.p.rect_filled(r, 3.0, if attenue { fond.gamma_multiply(0.6) } else { fond });
        self.p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, theme::pal().bord));
        let mut texte = trf("{chemin} · modifié {date}", &[("chemin", &chemin.display()), ("date", &fsmodel::date_txt(modif))]);
        if r.width().min(r.height()) >= theme::zoom().seuil_contenu_px {
            let cache = self.cache;
            match cache.get(chemin) {
                Some(Etat::Pret(v)) => {
                    let noeuds = enfants(v, self.caches);
                    texte.push_str(&format!(" · {}", trf("{n} élément(s)", &[("n", &noeuds.len())])));
                    self.hits.push(Hit { ecran: r, monde: m, chemin: Some(chemin.to_path_buf()), dossier: true, page: None, texte: texte.clone() });
                    if noeuds.is_empty() {
                        self.note(r, &tr("Dossier vide"));
                    }
                    self.contenu(&noeuds, m, prof, lisible(r, (tete(m) * self.cam.k) as f32));
                }
                Some(Etat::EnCours) => {
                    self.hits.push(Hit { ecran: r, monde: m, chemin: Some(chemin.to_path_buf()), dossier: true, page: None, texte: texte.clone() });
                    self.note(r, "…");
                }
                Some(Etat::Erreur) => {
                    self.hits.push(Hit { ecran: r, monde: m, chemin: Some(chemin.to_path_buf()), dossier: true, page: None, texte: texte.clone() });
                    self.note(r, &tr("Accès refusé"));
                }
                None => {
                    self.hits.push(Hit { ecran: r, monde: m, chemin: Some(chemin.to_path_buf()), dossier: true, page: None, texte: texte.clone() });
                    self.charger.push(chemin.to_path_buf());
                }
            }
        } else {
            self.hits.push(Hit { ecran: r, monde: m, chemin: Some(chemin.to_path_buf()), dossier: true, page: None, texte });
        }
        let couleur = if attenue { theme::pal().texte_pale } else { theme::pal().texte_bande };
        self.libelle(r, (tete(m) * self.cam.k) as f32, nom, modif, couleur, permis);
        if self.selection.as_deref() == Some(chemin) {
            self.p.rect_stroke(r, 3.0, Stroke::new(2.0_f32, theme::pal().accent));
        }
        self.marquer_recherche(chemin, r);
    }

    fn note(&self, r: Rect, t: &str) {
        if r.width() > 80.0 && r.height() > 50.0 {
            let fs = (r.height() * 0.06).clamp(11.0, 18.0);
            self.p.text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional(fs), theme::pal().texte_pale);
        }
    }

    /// Nom d'une tuile : en-tête sur bande sombre si la place le permet, sinon étiquette centrée.
    fn libelle(&self, r: Rect, tete_px: f32, nom: &str, modif: Option<SystemTime>, couleur: Color32, permis: bool) {
        let age = fsmodel::couleur_age(modif);
        let p = self.p.with_clip_rect(r.intersect(self.vue));
        if lisible(r, tete_px) {
            let fs = (tete_px * 0.6).clamp(11.0, 34.0);
            let bande = Rect::from_min_size(r.min + vec2(1.0, 1.0), vec2(r.width() - 2.0, tete_px - 1.0));
            p.rect_filled(bande, 2.0, theme::pal().bande);
            p.rect_filled(Rect::from_min_size(bande.min, vec2((fs * 0.2).max(3.0), bande.height())), 0.0, age);
            let pad = fs * 0.6;
            let g_age = p.layout_no_wrap(fsmodel::age_txt(modif), FontId::monospace(fs * 0.7), age);
            let place_age = r.width() > g_age.size().x + fs * 6.0;
            let y = bande.center().y;
            if place_age {
                p.galley(pos2(bande.right() - pad - g_age.size().x, y - g_age.size().y / 2.0), g_age.clone(), age);
            }
            let maxw = bande.width() - pad * 2.0 - if place_age { g_age.size().x + pad } else { 0.0 };
            let g = tronque(&p, nom, FontId::proportional(fs), couleur, maxw);
            p.galley(pos2(bande.left() + pad, y - g.size().y / 2.0), g, couleur);
        } else if permis && r.width() > 34.0 && r.height() > 14.0 {
            let fs = (r.height() * 0.32).clamp(9.0, 15.0);
            let couleur = if theme::texte_sur(couleur) == Color32::WHITE { Color32::WHITE } else { couleur };
            let g = tronque(&p, nom, FontId::proportional(fs), couleur, r.width() - 10.0);
            let pastille = Rect::from_center_size(r.center(), g.size() + vec2(10.0, 4.0));
            p.rect_filled(pastille, 4.0, Color32::from_rgba_unmultiplied(8, 10, 13, 210));
            p.rect_filled(Rect::from_min_size(pastille.min + vec2(0.0, 2.0), vec2(2.5, pastille.height() - 4.0)), 0.0, age);
            p.galley(pastille.min + vec2(5.0, 2.0), g, couleur);
        }
    }

    fn fichier(&mut self, e: &Entree, m: R, permis: bool) {
        let r = self.ecran(m);
        if !self.visible(r) {
            return;
        }
        let c = e.famille.couleur();
        let mini = r.width().min(r.height());
        self.hits.push(Hit {
            ecran: r,
            monde: m,
            chemin: Some(e.chemin.clone()),
            dossier: false,
            page: None,
            texte: trf("{nom} · {type} · {taille} · modifié {date}", &[("nom", &e.nom), ("type", &e.famille.nom_affiche()), ("taille", &fsmodel::taille_txt(e.taille)), ("date", &fsmodel::date_txt(e.modif))]),
        });
        if mini < 10.0 {
            self.p.rect_filled(r.shrink(0.5), 1.0, c.gamma_multiply(0.7));
            return;
        }
        let p = self.p.with_clip_rect(r.intersect(self.vue));
        p.rect_filled(r, 4.0, theme::pal().carte);
        if self.selection.as_deref() == Some(e.chemin.as_path()) {
            self.p.rect_stroke(r.expand(1.0), 4.0, Stroke::new(2.0_f32, theme::pal().accent));
        }
        self.marquer_recherche(&e.chemin, r);
        let bande = (r.height() * 0.03).clamp(2.0, 4.0);
        p.rect_filled(Rect::from_min_size(r.min, vec2(r.width(), bande)), 0.0, c);
        p.rect_filled(Rect::from_min_size(r.min, vec2((mini * 0.015).clamp(2.0, 4.0), r.height())), 0.0, fsmodel::couleur_age(e.modif));
        let fs = (r.height() * 0.15).clamp(9.0, 22.0);
        if permis && r.width() > 40.0 && r.height() > 16.0 {
            let pad = fs * 0.6;
            let mut y = r.top() + bande + pad * 0.5;
            let g = tronque(&p, &e.nom, FontId::proportional(fs), theme::pal().texte, r.width() - pad * 2.0);
            p.galley(pos2(r.left() + pad, y), g, theme::pal().texte);
            y += fs * 1.3;
            if r.height() > fs * 3.4 {
                let genre = if e.ext.is_empty() { e.famille.nom_affiche() } else { e.ext.to_uppercase() };
                let meta = format!("{genre} · {} · {}", fsmodel::taille_txt(e.taille), fsmodel::age_txt(e.modif));
                let g = tronque(&p, &meta, FontId::monospace(fs * 0.62), theme::pal().texte_doux, r.width() - pad * 2.0);
                p.galley(pos2(r.left() + pad, y), g, theme::pal().texte_doux);
                y += fs * 1.1;
            }
            // Aperçu : la miniature Windows si la tuile est assez grande, sinon l'extension en gros.
            let zone = Rect::from_min_max(pos2(r.left() + pad, y + pad * 0.5), pos2(r.right() - pad, r.bottom() - pad));
            if mini > theme::zoom().miniature_des_px && zone.height() > 30.0 {
                let nb = self.pages.get(&e.chemin).copied().unwrap_or(1);
                if nb > 1 && self.explores.contains(&e.chemin) {
                    self.pages_pdf(e, zone, nb);
                } else {
                    self.miniature(&p, e, 0, zone);
                    if nb > 1 {
                        let g = p.layout_no_wrap(trf("{n} pages · clic pour les voir", &[("n", &nb)]), FontId::monospace(11.0), Color32::WHITE);
                        let fond = Align2::RIGHT_BOTTOM.anchor_size(zone.right_bottom(), g.size() + vec2(10.0, 6.0));
                        p.rect_filled(fond, 4.0, Color32::from_rgba_unmultiplied(8, 10, 13, 220));
                        p.galley(fond.min + vec2(5.0, 3.0), g, Color32::WHITE);
                    }
                }
            }
        }
    }

    /// Pendant une recherche : les résultats en or, le chemin qui y mène en or fin, le reste assombri.
    fn marquer_recherche(&self, chemin: &Path, r: Rect) {
        if !self.recherche_active {
            return;
        }
        if self.trouves.contains(chemin) {
            self.p.rect_stroke(r.expand(1.5), 4.0, Stroke::new(3.0_f32, theme::pal().trouve));
        } else if self.ancetres.contains(chemin) {
            self.p.rect_stroke(r, 3.0, Stroke::new(1.2_f32, theme::pal().accent));
        } else if chemin.parent().is_some_and(|p| self.ancetres.contains(p)) {
            self.p.rect_filled(r, 3.0, theme::pal().voile);
        }
    }

    /// Coordonnées du monde d'un rectangle de l'écran.
    fn monde_de(&self, r: Rect) -> R {
        let k = self.cam.k;
        [
            (r.min.x - self.centre.x) as f64 / k + self.cam.cx,
            (r.min.y - self.centre.y) as f64 / k + self.cam.cy,
            r.width() as f64 / k,
            r.height() as f64 / k,
        ]
    }

    /// Miniature d'un fichier (ou d'une page de PDF) dans une zone de l'écran, à la résolution qu'il faut.
    fn miniature(&mut self, p: &Painter, e: &Entree, page: u32, zone: Rect) {
        let c = e.famille.couleur();
        // Résolution adaptée à la taille réelle à l'écran : on redemande en plus grand quand la tuile grandit.
        let px = zone.width().max(zone.height()) * p.ctx().pixels_per_point();
        let besoin = [256, 512, 1024, 2048].into_iter().find(|&n| n as f32 >= px).unwrap_or(2048);
        let textures = self.textures;
        match textures.get(&(e.chemin.clone(), page)) {
            Some((niveau, Some(t))) => {
                let s = t.size_vec2();
                let f = (zone.width() / s.x).min(zone.height() / s.y);
                let dest = Rect::from_center_size(zone.center(), s * f);
                p.image(t.id(), dest, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                if *niveau < besoin {
                    self.vouloir.push((e.chemin.clone(), page, besoin));
                }
            }
            deja => {
                let absent = deja.is_none();
                if absent {
                    self.vouloir.push((e.chemin.clone(), page, besoin));
                }
                if page == 0 && !e.ext.is_empty() {
                    let big = (zone.height() * 0.3).min(zone.width() * 0.22).min(90.0);
                    let coul = if absent { c.gamma_multiply(0.45) } else { c };
                    let g = tronque(p, &e.ext.to_uppercase(), FontId::proportional(big), coul, zone.width() * 0.9);
                    p.galley(zone.center() - g.size() / 2.0, g, coul);
                }
            }
        }
    }

    /// Un PDF exploré : toutes ses pages en grille, chacune zoomable et rendue à la demande.
    fn pages_pdf(&mut self, e: &Entree, zone: Rect, nb: u32) {
        let m = self.monde_de(zone);
        let n = nb.min(500) as usize;
        let ecart = m[2].min(m[3]) * 0.015;
        for (i, rm) in grille_format(n, m, ecart, 0.71).into_iter().enumerate() {
            let r = self.ecran(rm);
            if !self.visible(r) {
                continue;
            }
            let p = self.p.with_clip_rect(r.intersect(self.vue));
            p.rect_filled(r, 2.0, theme::pal().page_vide);
            self.hits.push(Hit {
                ecran: r,
                monde: rm,
                chemin: Some(e.chemin.clone()),
                dossier: false,
                page: Some(i as u32),
                texte: trf("{nom} · page {page} sur {nb} · double-clic pour ouvrir", &[("nom", &e.nom), ("page", &(i + 1)), ("nb", &nb)]),
            });
            if r.width().min(r.height()) >= 24.0 {
                self.miniature(&p, e, i as u32, r.shrink(2.0));
            }
            if r.height() > 60.0 {
                let g = p.layout_no_wrap(format!("{}", i + 1), FontId::monospace(11.0), Color32::WHITE);
                let fond = Align2::CENTER_BOTTOM.anchor_size(r.center_bottom() - vec2(0.0, 4.0), g.size() + vec2(10.0, 4.0));
                p.rect_filled(fond, 4.0, Color32::from_rgba_unmultiplied(8, 10, 13, 200));
                p.galley(fond.min + vec2(5.0, 2.0), g, Color32::WHITE);
            }
        }
    }
}

/// Texte sur une ligne, coupé avec « … » s'il dépasse la largeur donnée.
fn tronque(p: &Painter, t: &str, font: FontId, couleur: Color32, maxw: f32) -> Arc<Galley> {
    let g = p.layout_no_wrap(t.to_string(), font.clone(), couleur);
    if g.size().x <= maxw || maxw <= 0.0 {
        return g;
    }
    let chars: Vec<char> = t.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let s: String = chars[..mid].iter().collect::<String>() + "…";
        if p.layout_no_wrap(s, font.clone(), couleur).size().x <= maxw {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    p.layout_no_wrap(chars[..lo].iter().collect::<String>() + "…", font, couleur)
}

fn bulle(p: &Painter, pos: Pos2, ancre: Align2, t: &str, couleur: Color32) {
    let g = p.layout_no_wrap(t.to_string(), FontId::monospace(12.0), couleur);
    let r = ancre.anchor_size(pos, g.size() + vec2(14.0, 8.0));
    p.rect_filled(r, 5.0, Color32::from_rgba_unmultiplied(8, 10, 13, 225));
    p.galley(r.min + vec2(7.0, 4.0), g, couleur);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grille_egale_et_dans_le_cadre() {
        for n in [1, 2, 7, 30, 1000] {
            let cases = grille(n, [0.0, 0.0, 1600.0, 1000.0], 4.0);
            assert_eq!(cases.len(), n);
            let a0 = cases[0][2] * cases[0][3];
            for c in &cases {
                assert!((c[2] * c[3] - a0).abs() < 1e-6, "toutes les cases ont la même surface");
                assert!(c[0] >= 0.0 && c[1] >= 0.0 && c[0] + c[2] <= 1600.0 + 1e-6 && c[1] + c[3] <= 1000.0 + 1e-6);
            }
        }
    }
}
