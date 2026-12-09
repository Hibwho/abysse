//! L'application : deux panneaux à onglets, favoris et actions à gauche, aperçu à droite, vue zoom (F3).

use crate::apercu::Apercu;
use crate::config::{self, Config, Favori};
use crate::editeur::Editeur;
use crate::visionneuse::Visionneuse;
use crate::fsmodel::{self, Entree, Famille};
use crate::i18n::{tr, trf};
use crate::annuler::Annulable;
use crate::ops::{nom_libre, Conflit, Op, Ops};
use crate::presse;
use crate::panneau::{Onglet, Panneau};
use crate::shell::{self, Vignettes};
use crate::theme;
use crate::zoom::{self, Zoom};
use eframe::egui::{self, Align, Event, Key, Layout, Modifiers, RichText, Sense, Stroke, TextureHandle};
use egui_extras::{Column, TableBuilder};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;


#[derive(Serialize, Deserialize, Default)]
struct Sauvegarde {
    onglets: [Vec<PathBuf>; 2],
    actifs: [usize; 2],
    panneau_actif: usize,
    apercu: bool,
    caches: bool,
}

enum Cmd {
    Activer(usize),
    Ouvrir(PathBuf),
    OuvrirAvecChoix(PathBuf),
    /// Fichier, avec quoi (« integre », « windows » ou nom d'appli), retenir pour cette extension.
    OuvrirAvec(PathBuf, String, bool),
    AnnulerChoix,
    Proprietes(PathBuf, Option<&'static str>),
    RenommerFenetre(PathBuf),
    ValiderRenommageFenetre(PathBuf, String),
    AnnulerRenommageFenetre,
    AfficherDansExplorateur(PathBuf),
    CorbeilleSelection(PathBuf),
    Aller(usize, PathBuf),
    Parent(usize),
    Precedent(usize),
    Suivant(usize),
    NouvelOnglet(usize, PathBuf),
    FermerOnglet(usize, usize),
    ChoisirOnglet(usize, usize),
    CopierVers(Vec<PathBuf>, usize),
    DeplacerVers(Vec<PathBuf>, usize),
    Corbeille(Vec<PathBuf>, usize),
    Renommer(usize, PathBuf),
    ValiderRenommage(usize, PathBuf, String),
    AnnulerRenommage(usize),
    NouveauDossier(usize),
    MenuWindows(Vec<PathBuf>),
    Action(usize, PathBuf),
    CopierChemin(Vec<PathBuf>),
    AjouterFavori(PathBuf),
    RetirerFavori(usize),
    BasculerZoom,
    ChoisirVue(Vue),
    FermerDocument(usize),
    FermerZoom,
    Confirmer,
    Annuler,
    /// Fichiers vers le presse-papiers Windows (vrai = couper).
    CopierPresse(Vec<PathBuf>, bool),
    Coller,
    AnnulerDerniere,
    Rechercher(usize, String),
    QuitterRecherche(usize),
    /// Glisser-déposer Windows avec ces fichiers.
    Glisser(Vec<PathBuf>),
    /// Fichiers déposés dans un dossier.
    Deposer(Vec<PathBuf>, PathBuf),
}

/// Ce que montre la zone centrale : les panneaux, la vue zoom, ou un document ouvert.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Vue {
    Panneaux,
    Zoom,
    Document(usize),
    Reglages,
}

/// Un document ouvert dans un onglet : PDF (visionneuse) ou texte (éditeur).
enum Document {
    Pdf(Visionneuse),
    Texte(Editeur),
}

impl Document {
    fn chemin(&self) -> &Path {
        match self {
            Document::Pdf(v) => &v.chemin,
            Document::Texte(e) => &e.chemin,
        }
    }
    fn titre(&self) -> String {
        match self {
            Document::Pdf(v) => v.titre(),
            Document::Texte(e) => e.titre(),
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui) {
        match self {
            Document::Pdf(v) => v.ui(ui),
            Document::Texte(e) => e.ui(ui),
        }
    }
    /// Faux quand l'éditeur a été fermé depuis sa barre « modifications non enregistrées ».
    fn ouvert(&self) -> bool {
        match self {
            Document::Pdf(_) => true,
            Document::Texte(e) => e.ouvert(),
        }
    }
    fn demander_fermeture(&mut self) -> bool {
        match self {
            Document::Pdf(_) => true,
            Document::Texte(e) => e.demander_fermeture(),
        }
    }
}

/// Copie ou déplacement en attente de confirmation, avec les conflits trouvés à l'arrivée.
struct OpPrevue {
    op: Op,
    conflits: Vec<PathBuf>,
}

/// Icônes système mises en cache : par type de fichier, ou par chemin pour les .exe/.lnk/.ico.
#[derive(Default)]
struct Icones {
    cache: HashMap<String, Option<TextureHandle>>,
}

impl Icones {
    fn get(&mut self, ctx: &egui::Context, e: &Entree) -> Option<egui::TextureId> {
        let par_chemin = matches!(e.ext.as_str(), "exe" | "lnk" | "ico" | "url" | "msi" | "appref-ms");
        let cle = if e.dossier {
            "<dossier>".to_string()
        } else if par_chemin {
            e.chemin.display().to_string()
        } else {
            format!(".{}", e.ext)
        };
        self.cache
            .entry(cle.clone())
            .or_insert_with(|| {
                shell::icone(&e.chemin, e.dossier, !par_chemin).map(|i| {
                    ctx.load_texture(cle, egui::ColorImage::from_rgba_unmultiplied([i.l, i.h], &i.px), egui::TextureOptions::LINEAR)
                })
            })
            .as_ref()
            .map(|t| t.id())
    }
}

pub struct App {
    panneaux: [Panneau; 2],
    actif: usize,
    config: Config,
    icones: Icones,
    vignettes: Vignettes,
    apercu: Apercu,
    ops: Ops,
    statut: String,
    caches: bool,
    apercu_visible: bool,
    zoom: Option<Zoom>,
    hwnd: Option<isize>,
    operation: Option<OpPrevue>,
    /// Ce que Ctrl+Z peut défaire, du plus ancien au plus récent.
    journal: Vec<Annulable>,
    ctrl_v_avant: bool,
    requete_zoom: String,
    focus_zoom_recherche: bool,
    rects_panneaux: [egui::Rect; 2],
    adresse: [Option<String>; 2],
    focus_filtre: [bool; 2],
    lecteurs: Vec<PathBuf>,
    /// Onglets de documents ouverts (PDF, texte), affichés en haut.
    documents: Vec<Document>,
    vue: Vue,
    /// La configuration telle qu'enregistrée, pour savoir si l'écran Réglages a des changements en attente.
    config_enregistree: Config,
    /// Les réglages actuellement appliqués (thème, langue…), pour réappliquer dès qu'ils changent.
    reglages_appliques: config::Reglages,
    reglages_ouverts: bool,
    /// Contexte egui, pour créer des fenêtres (visionneuse) hors de `update`.
    ctx: egui::Context,
    /// Fenêtre « Ouvrir avec » : fichier, case « toujours » cochée.
    choix: Option<(PathBuf, bool)>,
    /// Infos de l'élément sélectionné, recalculées seulement quand la sélection change.
    info_sel: Option<InfoSel>,
    /// Renommage depuis le panneau « Sélection » (utile dans la vue zoom) : élément, nouveau nom, focus à donner.
    renommage: Option<(PathBuf, String, bool)>,
}

/// Ce qu'on affiche dans le panneau « Sélection ».
struct InfoSel {
    chemin: PathBuf,
    dossier: bool,
    taille: u64,
    elements: Option<usize>,
    cree: Option<std::time::SystemTime>,
    modifie: Option<std::time::SystemTime>,
    accede: Option<std::time::SystemTime>,
    lecture_seule: bool,
    cache: bool,
}

impl InfoSel {
    fn lire(p: &Path) -> Option<InfoSel> {
        let m = std::fs::metadata(p).ok()?;
        #[cfg(windows)]
        let cache = {
            use std::os::windows::fs::MetadataExt;
            m.file_attributes() & 0x2 != 0
        };
        #[cfg(not(windows))]
        let cache = p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
        Some(InfoSel {
            chemin: p.to_path_buf(),
            dossier: m.is_dir(),
            taille: if m.is_dir() { 0 } else { m.len() },
            elements: if m.is_dir() { std::fs::read_dir(p).ok().map(|d| d.count()) } else { None },
            cree: m.created().ok(),
            modifie: m.modified().ok(),
            accede: m.accessed().ok(),
            lecture_seule: m.permissions().readonly(),
            cache,
        })
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let s: Sauvegarde = cc.storage.and_then(|s| eframe::get_value(s, eframe::APP_KEY)).unwrap_or_default();
        let (config, erreur) = Config::charger();
        theme::appliquer(&config.reglages, &cc.egui_ctx);
        crate::i18n::choisir(&config.reglages.langue);
        let config_copie = config.clone();
        // Premier lancement : le dossier personnel à gauche, les téléchargements à droite.
        let maison = dirs::home_dir().unwrap_or_else(|| PathBuf::from(r"C:\"));
        let mut defauts = [vec![maison.clone()], vec![dirs::download_dir().unwrap_or(maison)]];
        for (i, p) in config.reglages.dossiers_depart.iter().enumerate().take(2) {
            if p.is_dir() {
                defauts[i] = vec![p.clone()];
            }
        }
        let panneau = |i: usize| {
            let chemins = if s.onglets[i].is_empty() { defauts[i].clone() } else { s.onglets[i].clone() };
            Panneau::new(chemins, s.actifs[i], s.caches)
        };
        App {
            panneaux: [panneau(0), panneau(1)],
            actif: s.panneau_actif.min(1),
            config,
            icones: Icones::default(),
            vignettes: Vignettes::new(cc.egui_ctx.clone()),
            apercu: Apercu::new(),
            ops: Ops::new(),
            statut: erreur.unwrap_or_else(|| tr("Prêt. F1 n'existe pas encore : les raccourcis sont en bas à droite.")),
            caches: s.caches,
            apercu_visible: s.apercu || s.onglets[0].is_empty(),
            zoom: None,
            hwnd: None,
            operation: None,
            journal: Vec::new(),
            ctrl_v_avant: false,
            requete_zoom: String::new(),
            focus_zoom_recherche: false,
            rects_panneaux: [egui::Rect::NOTHING; 2],
            adresse: [None, None],
            focus_filtre: [false, false],
            lecteurs: fsmodel::lecteurs(),
            documents: Vec::new(),
            vue: Vue::Panneaux,
            config_enregistree: config_copie.clone(),
            reglages_appliques: config_copie.reglages,
            reglages_ouverts: false,
            ctx: cc.egui_ctx.clone(),
            choix: None,
            info_sel: None,
            renommage: None,
        }
    }

    fn ctx_clone(&self) -> egui::Context {
        self.ctx.clone()
    }

    fn recharger_tout(&mut self) {
        for p in &mut self.panneaux {
            p.onglet().recharger(self.caches);
        }
    }

    fn clavier(&mut self, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let p = self.actif;
        let caches = self.caches;
        let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
        let (shift, alt, cmd) = (Modifiers::SHIFT, Modifiers::ALT, Modifiers::COMMAND);

        // Les combinaisons avec modificateur d'abord, pour qu'elles ne soient pas prises pour la touche seule.
        if k(alt, Key::ArrowUp) {
            cmds.push(Cmd::Parent(p));
        }
        if k(alt, Key::ArrowLeft) {
            cmds.push(Cmd::Precedent(p));
        }
        if k(alt, Key::ArrowRight) {
            cmds.push(Cmd::Suivant(p));
        }
        if k(cmd | shift, Key::C) {
            cmds.push(Cmd::CopierChemin(self.panneaux[p].onglet_ref().cibles()));
        }
        if k(cmd, Key::Tab) {
            let pan = &mut self.panneaux[p];
            pan.actif = (pan.actif + 1) % pan.onglets.len();
        }
        if k(cmd, Key::T) {
            cmds.push(Cmd::NouvelOnglet(p, self.panneaux[p].onglet_ref().chemin.clone()));
        }
        if k(cmd, Key::W) {
            cmds.push(Cmd::FermerOnglet(p, self.panneaux[p].actif));
        }
        if k(cmd, Key::L) {
            self.adresse[p] = Some(self.panneaux[p].onglet_ref().chemin.display().to_string());
        }
        if k(cmd, Key::F) {
            self.focus_filtre[p] = true;
        }
        if k(cmd, Key::H) {
            self.caches = !self.caches;
            for pan in &mut self.panneaux {
                pan.onglet().filtrer(self.caches);
            }
        }
        if k(cmd, Key::A) {
            let o = self.panneaux[p].onglet();
            o.selection = o.vis.iter().map(|&i| o.entrees[i].chemin.clone()).collect();
        }
        let o = self.panneaux[p].onglet();
        if k(shift, Key::ArrowDown) {
            o.deplacer_curseur(1, true);
        }
        if k(shift, Key::ArrowUp) {
            o.deplacer_curseur(-1, true);
        }
        if k(Modifiers::NONE, Key::ArrowDown) {
            o.deplacer_curseur(1, false);
        }
        if k(Modifiers::NONE, Key::ArrowUp) {
            o.deplacer_curseur(-1, false);
        }
        if k(Modifiers::NONE, Key::PageDown) {
            o.deplacer_curseur(20, false);
        }
        if k(Modifiers::NONE, Key::PageUp) {
            o.deplacer_curseur(-20, false);
        }
        if k(Modifiers::NONE, Key::Home) {
            o.deplacer_curseur(-1_000_000, false);
        }
        if k(Modifiers::NONE, Key::End) {
            o.deplacer_curseur(1_000_000, false);
        }
        if k(Modifiers::NONE, Key::Space) {
            let c = o.curseur;
            o.basculer_selection(c);
            o.deplacer_curseur(1, false);
        }
        if k(Modifiers::NONE, Key::Escape) {
            if o.recherche.is_some() {
                o.quitter_recherche(caches);
            }
            o.selection.clear();
            if !o.filtre.is_empty() {
                o.filtre.clear();
                o.filtrer(caches);
            }
        }
        let cibles = o.cibles();
        let courant = o.courant().map(|e| e.chemin.clone());
        if k(Modifiers::NONE, Key::Enter) {
            cmds.push(Cmd::Activer(p));
        }
        if k(Modifiers::NONE, Key::Backspace) {
            cmds.push(Cmd::Parent(p));
        }
        if k(Modifiers::NONE, Key::Tab) {
            self.actif = 1 - p;
        }
        if k(Modifiers::NONE, Key::F2) {
            if let Some(c) = courant {
                cmds.push(Cmd::Renommer(p, c));
            }
        }
        if k(Modifiers::NONE, Key::F5) {
            cmds.push(Cmd::CopierVers(cibles.clone(), p));
        }
        if k(Modifiers::NONE, Key::F6) {
            cmds.push(Cmd::DeplacerVers(cibles.clone(), p));
        }
        if k(Modifiers::NONE, Key::F7) {
            cmds.push(Cmd::NouveauDossier(p));
        }
        if k(Modifiers::NONE, Key::Delete) {
            cmds.push(Cmd::Corbeille(cibles, p));
        }
        if k(Modifiers::NONE, Key::F9) {
            self.apercu_visible = !self.apercu_visible;
        }
        // Recherche par frappe : les lettres tapées placent le curseur sur le premier nom correspondant.
        let textes: Vec<String> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    Event::Text(t) if !t.trim().is_empty() => Some(t.clone()),
                    _ => None,
                })
                .collect()
        });
        for t in textes {
            self.panneaux[p].onglet().frapper(&t);
        }
    }

    fn executer(&mut self, ctx: &egui::Context, cmd: Cmd) {
        let caches = self.caches;
        match cmd {
            Cmd::Activer(p) => {
                let o = self.panneaux[p].onglet();
                if let Some(e) = o.courant().cloned() {
                    if e.dossier {
                        o.aller(e.chemin, caches);
                    } else {
                        self.ouvrir_fichier(e.chemin);
                    }
                }
            }
            Cmd::Ouvrir(chemin) => self.ouvrir_fichier(chemin),
            Cmd::OuvrirAvecChoix(chemin) => self.choix = Some((chemin, false)),
            Cmd::OuvrirAvec(chemin, avec, toujours) => {
                self.choix = None;
                if toujours {
                    let ext = chemin.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                    if !ext.is_empty() {
                        self.config.memoriser(&ext, &avec);
                        self.enregistrer_config();
                    }
                }
                self.ouvrir_avec(&chemin, &avec);
            }
            Cmd::AnnulerChoix => self.choix = None,
            Cmd::Proprietes(chemin, page) => {
                if let Err(e) = shell::proprietes(self.hwnd, &chemin, page) {
                    self.statut = e;
                }
            }
            Cmd::RenommerFenetre(chemin) => {
                let nom = fsmodel::nom_court(&chemin);
                self.renommage = Some((chemin, nom, true));
            }
            Cmd::AnnulerRenommageFenetre => self.renommage = None,
            Cmd::ValiderRenommageFenetre(chemin, nouveau) => {
                self.renommage = None;
                let nouveau = nouveau.trim();
                if nouveau.is_empty() || Some(nouveau) == chemin.file_name().and_then(|n| n.to_str()) {
                    return;
                }
                let dest = chemin.with_file_name(nouveau);
                if dest.exists() && !dest.to_string_lossy().eq_ignore_ascii_case(&chemin.to_string_lossy()) {
                    self.statut = trf("« {nom} » existe déjà.", &[("nom", &nouveau)]);
                } else if let Err(e) = std::fs::rename(&chemin, &dest) {
                    self.statut = trf("Renommage impossible : {erreur}", &[("erreur", &e)]);
                } else {
                    self.statut = trf("Renommé en « {nom} » (Ctrl+Z pour annuler)", &[("nom", &nouveau)]);
                    self.journal.push(Annulable::Renommage { de: chemin.clone(), vers: dest.clone() });
                    self.apres_changement(&chemin);
                }
            }
            Cmd::AfficherDansExplorateur(chemin) => {
                if let Err(e) = shell::executer("explorer.exe", &[format!("/select,{}", chemin.display())]) {
                    self.statut = e;
                }
            }
            Cmd::CorbeilleSelection(chemin) => match trash::delete(&chemin) {
                Ok(()) => {
                    self.statut = trf("« {nom} » mis à la corbeille (Ctrl+Z pour annuler)", &[("nom", &fsmodel::nom_court(&chemin))]);
                    self.journal.push(Annulable::Corbeille { chemins: vec![chemin.clone()] });
                    self.apres_changement(&chemin);
                }
                Err(e) => self.statut = trf("Corbeille impossible : {erreur}", &[("erreur", &e)]),
            },
            Cmd::Aller(p, chemin) => {
                if chemin.is_dir() {
                    self.panneaux[p].onglet().aller(chemin, caches);
                    self.actif = p;
                } else {
                    self.statut = trf("Dossier introuvable : {chemin}", &[("chemin", &chemin.display())]);
                }
            }
            Cmd::Parent(p) => self.panneaux[p].onglet().parent(caches),
            Cmd::Precedent(p) => self.panneaux[p].onglet().precedent(caches),
            Cmd::Suivant(p) => self.panneaux[p].onglet().suivant(caches),
            Cmd::NouvelOnglet(p, chemin) => {
                let pan = &mut self.panneaux[p];
                pan.onglets.push(Onglet::nouveau(chemin, caches));
                pan.actif = pan.onglets.len() - 1;
            }
            Cmd::FermerOnglet(p, i) => {
                let pan = &mut self.panneaux[p];
                if pan.onglets.len() > 1 && i < pan.onglets.len() {
                    pan.onglets.remove(i);
                    pan.actif = pan.actif.min(pan.onglets.len() - 1);
                }
            }
            Cmd::ChoisirOnglet(p, i) => {
                self.panneaux[p].actif = i;
                self.actif = p;
            }
            Cmd::CopierVers(src, p) | Cmd::DeplacerVers(src, p) if src.is_empty() => {
                let _ = p;
                self.statut = tr("Rien à copier : place le curseur sur un élément.");
            }
            Cmd::CopierVers(src, p) => {
                let dest = self.panneaux[1 - p].onglet_ref().chemin.clone();
                self.preparer(Op { sources: src, dest, deplacer: false, conflit: Conflit::GarderLesDeux }, true);
            }
            Cmd::DeplacerVers(src, p) => {
                let dest = self.panneaux[1 - p].onglet_ref().chemin.clone();
                self.preparer(Op { sources: src, dest, deplacer: true, conflit: Conflit::GarderLesDeux }, true);
            }
            Cmd::Corbeille(src, p) => {
                if src.is_empty() {
                    return;
                }
                match trash::delete_all(&src) {
                    Ok(()) => {
                        self.statut = trf("{quoi} mis à la corbeille (Ctrl+Z pour annuler)", &[("quoi", &decrire(&src))]);
                        self.journal.push(Annulable::Corbeille { chemins: src.clone() });
                    }
                    Err(e) => self.statut = trf("Corbeille impossible : {erreur}", &[("erreur", &e)]),
                }
                self.panneaux[p].onglet().recharger(caches);
            }
            Cmd::Renommer(p, chemin) => {
                let nom = fsmodel::nom_court(&chemin);
                self.panneaux[p].onglet().renommer = Some((chemin, nom, true));
            }
            Cmd::ValiderRenommage(p, chemin, nouveau) => {
                let o = self.panneaux[p].onglet();
                o.renommer = None;
                let nouveau = nouveau.trim();
                if nouveau.is_empty() || Some(nouveau) == chemin.file_name().and_then(|n| n.to_str()) {
                    return;
                }
                let dest = chemin.with_file_name(nouveau);
                if dest.exists() && !dest.to_string_lossy().eq_ignore_ascii_case(&chemin.to_string_lossy()) {
                    self.statut = trf("« {nom} » existe déjà.", &[("nom", &nouveau)]);
                } else if let Err(e) = std::fs::rename(&chemin, &dest) {
                    self.statut = trf("Renommage impossible : {erreur}", &[("erreur", &e)]);
                } else {
                    o.recharger(caches);
                    o.viser(&dest);
                    self.journal.push(Annulable::Renommage { de: chemin.clone(), vers: dest.clone() });
                }
            }
            Cmd::AnnulerRenommage(p) => self.panneaux[p].onglet().renommer = None,
            Cmd::NouveauDossier(p) => {
                let o = self.panneaux[p].onglet();
                let dest = nom_libre(&o.chemin.join(tr("Nouveau dossier")));
                match std::fs::create_dir(&dest) {
                    Ok(()) => {
                        o.recharger(caches);
                        o.viser(&dest);
                        o.renommer = Some((dest.clone(), fsmodel::nom_court(&dest), true));
                        self.journal.push(Annulable::NouveauDossier(dest.clone()));
                    }
                    Err(e) => self.statut = trf("Création impossible : {erreur}", &[("erreur", &e)]),
                }
            }
            Cmd::MenuWindows(chemins) => {
                if let Err(e) = shell::menu_windows(self.hwnd, &chemins) {
                    self.statut = trf("Menu Windows : {erreur}", &[("erreur", &e)]);
                }
                self.recharger_tout();
            }
            Cmd::Action(i, cible) => {
                if let Some(a) = self.config.actions.get(i) {
                    self.statut = match config::lancer(a, &cible) {
                        Ok(()) => trf("{nom} : {cible}", &[("nom", &a.nom), ("cible", &cible.display())]),
                        Err(e) => e,
                    };
                }
            }
            Cmd::CopierChemin(chemins) => {
                let t = chemins.iter().map(|c| c.display().to_string()).collect::<Vec<_>>().join("\r\n");
                ctx.copy_text(t);
                self.statut = trf("Chemin copié ({quoi}).", &[("quoi", &decrire(&chemins))]);
            }
            Cmd::AjouterFavori(chemin) => {
                if !self.config.favoris.iter().any(|f| f.chemin == chemin) {
                    self.config.favoris.push(Favori { nom: fsmodel::nom_court(&chemin), chemin });
                    self.enregistrer_config();
                }
            }
            Cmd::RetirerFavori(i) => {
                if i < self.config.favoris.len() {
                    self.config.favoris.remove(i);
                    self.enregistrer_config();
                }
            }
            Cmd::BasculerZoom => {
                if self.vue == Vue::Zoom {
                    self.vue = Vue::Panneaux;
                } else {
                    let racine = self.panneaux[self.actif].onglet_ref().chemin.clone();
                    if self.zoom.as_ref().map(|z| &z.racine) != Some(&racine) {
                        self.zoom = Some(Zoom::new(racine, ctx, self.config.bruit.clone(), self.caches));
                    }
                    self.vue = Vue::Zoom;
                }
            }
            Cmd::ChoisirVue(Vue::Reglages) => {
                self.reglages_ouverts = true;
                self.vue = Vue::Reglages;
            }
            Cmd::ChoisirVue(v) => {
                if v == Vue::Zoom && self.zoom.is_none() {
                    let racine = self.panneaux[self.actif].onglet_ref().chemin.clone();
                    self.zoom = Some(Zoom::new(racine, ctx, self.config.bruit.clone(), self.caches));
                }
                self.vue = v;
            }
            Cmd::FermerZoom => {
                self.zoom = None;
                if self.vue == Vue::Zoom {
                    self.vue = Vue::Panneaux;
                }
            }
            Cmd::FermerDocument(i) => {
                if let Some(d) = self.documents.get_mut(i) {
                    if d.demander_fermeture() {
                        self.retirer_document(i);
                    } else {
                        // Texte modifié : on montre l'onglet, avec sa question « enregistrer ? ».
                        self.vue = Vue::Document(i);
                    }
                }
            }
            Cmd::Confirmer => {
                if let Some(p) = self.operation.take() {
                    self.statut = format!("{}…", p.op.titre());
                    self.ops.lancer(p.op, ctx);
                }
            }
            Cmd::Annuler => self.operation = None,
            Cmd::CopierPresse(chemins, couper) => {
                if chemins.is_empty() {
                    return;
                }
                self.statut = match presse::ecrire_fichiers(self.hwnd, &chemins, couper) {
                    Ok(()) => {
                        let quoi = decrire(&chemins);
                        if couper {
                            trf("{quoi} coupé(s) : Ctrl+V pour coller, ici ou dans l'Explorateur", &[("quoi", &quoi)])
                        } else {
                            trf("{quoi} copié(s) : Ctrl+V pour coller, ici ou dans l'Explorateur", &[("quoi", &quoi)])
                        }
                    }
                    Err(e) => e,
                };
            }
            Cmd::Coller => {
                let dest = self.dossier_courant();
                match presse::lire_fichiers(self.hwnd) {
                    Some((sources, couper)) => self.preparer(Op { sources, dest, deplacer: couper, conflit: Conflit::GarderLesDeux }, false),
                    None => self.statut = tr("Le presse-papiers ne contient pas de fichiers."),
                }
            }
            Cmd::AnnulerDerniere => match self.journal.pop() {
                Some(a) => {
                    self.statut = match a.defaire() {
                        Ok(m) => m,
                        Err(e) => e,
                    };
                    self.recharger_tout();
                    self.info_sel = None;
                }
                None => self.statut = tr("Rien à annuler."),
            },
            Cmd::Rechercher(p, requete) => {
                let bruit = self.config.bruit.clone();
                self.panneaux[p].onglet().rechercher(&requete, bruit, caches, ctx);
            }
            Cmd::QuitterRecherche(p) => self.panneaux[p].onglet().quitter_recherche(caches),
            Cmd::Glisser(chemins) => {
                if let Err(e) = presse::glisser(self.hwnd, &chemins) {
                    self.statut = trf("Glisser : {erreur}", &[("erreur", &e)]);
                }
            }
            Cmd::Deposer(sources, dest) => {
                // Déposé à l'endroit d'où il vient : rien à faire.
                if sources.iter().all(|s| s.parent() == Some(dest.as_path())) {
                    return;
                }
                let deplacer = presse::depot_deplace(&sources, &dest);
                self.preparer(Op { sources, dest, deplacer, conflit: Conflit::GarderLesDeux }, false);
            }
        }
    }

    /// Avant une copie ou un déplacement : confirmation (F5/F6) ou, s'il y a des conflits, ce qu'il faut en faire.
    fn preparer(&mut self, op: Op, confirmer: bool) {
        if op.sources.is_empty() {
            self.statut = tr("Rien à copier : place le curseur sur un élément.");
            return;
        }
        let conflits = op.conflits();
        if confirmer || !conflits.is_empty() {
            self.operation = Some(OpPrevue { op, conflits });
        } else {
            self.statut = format!("{}…", op.titre());
            let ctx = self.ctx_clone();
            self.ops.lancer(op, &ctx);
        }
    }

    /// La vue zoom, seulement si c'est elle qui est affichée.
    fn zoom_affiche(&self) -> Option<&Zoom> {
        if self.vue == Vue::Zoom { self.zoom.as_ref() } else { None }
    }

    fn retirer_document(&mut self, i: usize) {
        if i >= self.documents.len() {
            return;
        }
        self.documents.remove(i);
        self.vue = match self.vue {
            Vue::Document(j) if j == i => {
                if self.documents.is_empty() { Vue::Panneaux } else { Vue::Document(i.min(self.documents.len() - 1)) }
            }
            Vue::Document(j) if j > i => Vue::Document(j - 1),
            v => v,
        };
    }

    /// Le dossier « où l'on est » : celui du panneau actif, ou la cible de la vue zoom.
    fn dossier_courant(&self) -> PathBuf {
        match self.zoom_affiche() {
            Some(z) => z.dossier_cible(),
            None => self.panneaux[self.actif].onglet_ref().chemin.clone(),
        }
    }

    /// Ouvre un fichier selon les règles « ouvrir avec » ; sans règle, le texte et le code demandent avec quoi.
    fn ouvrir_fichier(&mut self, chemin: PathBuf) {
        let ext = chemin.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if let Some(avec) = self.config.regle(&ext).map(str::to_string) {
            self.ouvrir_avec(&chemin, &avec);
        } else if matches!(Famille::depuis_ext(&ext), Famille::Code | Famille::Texte | Famille::Donnees) {
            self.choix = Some((chemin, false));
        } else if let Err(e) = shell::ouvrir(&chemin) {
            self.statut = e;
        }
    }

    fn ouvrir_avec(&mut self, chemin: &Path, avec: &str) {
        match avec {
            // Intégré : la visionneuse pour un PDF, l'éditeur de texte pour le reste.
            // Déjà ouvert dans un onglet : on y va.
            config::INTEGRE if self.documents.iter().any(|d| d.chemin() == chemin) => {
                if let Some(i) = self.documents.iter().position(|d| d.chemin() == chemin) {
                    self.vue = Vue::Document(i);
                }
            }
            // Intégré : la visionneuse pour un PDF, l'éditeur de texte pour le reste, chacun dans un onglet.
            config::INTEGRE if chemin.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) => {
                self.documents.push(Document::Pdf(Visionneuse::new(chemin, &self.ctx_clone())));
                self.vue = Vue::Document(self.documents.len() - 1);
            }
            config::INTEGRE => match Editeur::ouvrir(chemin) {
                Ok(e) => {
                    self.documents.push(Document::Texte(e));
                    self.vue = Vue::Document(self.documents.len() - 1);
                }
                Err(e) => self.statut = e,
            },
            config::WINDOWS => {
                if let Err(e) = shell::ouvrir(chemin) {
                    self.statut = e;
                }
            }
            nom => match self.config.applis.iter().find(|a| a.nom == nom) {
                Some(a) => {
                    self.statut = match config::lancer_appli(a, chemin) {
                        Ok(()) => trf("Ouvert avec {appli} : {nom}", &[("appli", &nom), ("nom", &fsmodel::nom_court(chemin))]),
                        Err(e) => e,
                    }
                }
                None => self.statut = trf("Appli « {appli} » absente de la configuration (section applis).", &[("appli", &nom)]),
            },
        }
    }

    /// Après un renommage ou une suppression : relire les panneaux et le dossier concerné dans la vue zoom.
    fn apres_changement(&mut self, chemin: &Path) {
        self.recharger_tout();
        self.info_sel = None;
        if let (Some(z), Some(parent)) = (&mut self.zoom, chemin.parent()) {
            z.invalider(parent);
        }
    }

    fn enregistrer_config(&mut self) {
        if let Err(e) = self.config.enregistrer() {
            self.statut = trf("Configuration non enregistrée : {erreur}", &[("erreur", &e)]);
        }
    }
}

fn decrire(v: &[PathBuf]) -> String {
    match v {
        [un] => trf("« {nom} »", &[("nom", &fsmodel::nom_court(un))]),
        _ => trf("{n} éléments", &[("n", &v.len())]),
    }
}


impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.hwnd.is_none() {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = frame.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    self.hwnd = Some(w.hwnd.get());
                }
            }
        }
        if self.config.reglages != self.reglages_appliques {
            theme::appliquer(&self.config.reglages, ctx);
            if self.config.reglages.langue != self.reglages_appliques.langue {
                crate::i18n::choisir(&self.config.reglages.langue);
            }
            self.reglages_appliques = self.config.reglages.clone();
        }
        let termines = self.ops.termines();
        if !termines.is_empty() {
            let mut messages = Vec::new();
            for r in termines {
                messages.push(r.message.clone());
                if r.ecrasement {
                    messages.push(tr("des fichiers existants ont été remplacés (Ctrl+Z ne pourra pas les rendre)"));
                }
                if !r.paires.is_empty() {
                    self.journal.push(if r.deplacer {
                        Annulable::Deplacement { paires: r.paires }
                    } else {
                        Annulable::Copie { crees: r.paires.into_iter().map(|(_, d)| d).collect() }
                    });
                }
            }
            self.statut = messages.join(" · ");
            self.recharger_tout();
        }
        if !self.ops.en_cours.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        for p in &mut self.panneaux {
            for o in &mut p.onglets {
                o.recevoir_recherche(self.caches);
            }
        }
        for (p, _page, _niveau, img) in self.vignettes.recues() {
            self.apercu.recevoir(ctx, &p, img);
        }
        for p in &mut self.panneaux {
            p.onglet().surveiller(self.caches);
        }

        let mut cmds = Vec::new();
        // Raccourcis valables partout (panneaux et zoom), hors saisie de texte et hors fenêtre de dialogue.
        let dialogue = self.choix.is_some() || self.operation.is_some() || self.renommage.is_some();
        if !dialogue && !ctx.wants_keyboard_input() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
                cmds.push(Cmd::AnnulerDerniere);
            }
            let (copie, coupe) = ctx.input(|i| (i.events.iter().any(|e| matches!(e, Event::Copy)), i.events.iter().any(|e| matches!(e, Event::Cut))));
            if copie || coupe {
                let cibles = match self.zoom_affiche() {
                    Some(z) => z.selection().into_iter().collect(),
                    None => self.panneaux[self.actif].onglet_ref().cibles(),
                };
                cmds.push(Cmd::CopierPresse(cibles, coupe));
            }
        }
        // Ctrl+V : egui ne le transmet pas quand le presse-papiers ne contient que des fichiers, on lit le clavier.
        let ctrl_v = presse::touche_enfoncee(presse::Touche::Ctrl) && presse::touche_enfoncee(presse::Touche::Lettre(b'V'));
        if ctrl_v && !self.ctrl_v_avant && !dialogue && !ctx.wants_keyboard_input() && ctx.input(|i| i.focused) {
            cmds.push(Cmd::Coller);
        }
        self.ctrl_v_avant = ctrl_v;
        // Fichiers déposés (depuis une autre appli ou depuis cette fenêtre) : dans le dossier sous la souris.
        let deposes: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !deposes.is_empty() {
            let ppp = ctx.pixels_per_point();
            let pos = presse::curseur_dans_fenetre(self.hwnd).map(|(x, y)| egui::pos2(x / ppp, y / ppp));
            let dest = match (self.zoom_affiche(), pos) {
                (Some(z), Some(p)) => z.dossier_sous(p).unwrap_or_else(|| z.dossier_cible()),
                (Some(z), None) => z.dossier_cible(),
                (None, p) => {
                    let i = p.and_then(|p| (0..2).find(|&i| self.rects_panneaux[i].contains(p))).unwrap_or(self.actif);
                    self.panneaux[i].onglet_ref().chemin.clone()
                }
            };
            cmds.push(Cmd::Deposer(deposes, dest));
        }
        if let Some((chemin, toujours)) = &mut self.choix {
            let ext = chemin.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let mut annuler = false;
            egui::Window::new(tr("Ouvrir avec"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(RichText::new(fsmodel::nom_court(chemin)).strong());
                    ui.add_space(6.0);
                    let mut retenu: Option<String> = None;
                    let integre = if ext == "pdf" { tr("Visionneuse intégrée") } else { tr("Éditeur intégré") };
                    if ui.button(integre).clicked() {
                        retenu = Some(config::INTEGRE.into());
                    }
                    for a in &self.config.applis {
                        if ui.button(&a.nom).on_hover_text(&a.programme).clicked() {
                            retenu = Some(a.nom.clone());
                        }
                    }
                    if ui.button(tr("Appli Windows par défaut")).clicked() {
                        retenu = Some(config::WINDOWS.into());
                    }
                    ui.add_space(6.0);
                    if !ext.is_empty() {
                        ui.checkbox(toujours, trf("Toujours ouvrir les .{ext} comme ça", &[("ext", &ext)]));
                    }
                    if let Some(avec) = retenu {
                        cmds.push(Cmd::OuvrirAvec(chemin.clone(), avec, *toujours));
                    }
                    ui.add_space(4.0);
                    if ui.small_button(tr("Annuler (Échap)")).clicked() {
                        annuler = true;
                    }
                });
            if annuler || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                cmds.push(Cmd::AnnulerChoix);
            }
        } else if let Some(prev) = &mut self.operation {
            let (mut lancer, mut annuler) = (false, false);
            egui::Window::new(if prev.op.deplacer { tr("Déplacer") } else { tr("Copier") })
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(trf("{question} ?", &[("question", &prev.op.titre())]));
                    if !prev.conflits.is_empty() {
                        ui.add_space(6.0);
                        ui.colored_label(theme::pal().accent, trf("{n} élément(s) existent déjà à l'arrivée :", &[("n", &prev.conflits.len())]));
                        for c in prev.conflits.iter().take(6) {
                            ui.label(RichText::new(format!("   {}", fsmodel::nom_court(c))).small());
                        }
                        if prev.conflits.len() > 6 {
                            ui.weak("   …");
                        }
                        ui.radio_value(&mut prev.op.conflit, Conflit::GarderLesDeux, tr("Garder les deux (la copie s'appelle « nom (2) »)"));
                        ui.radio_value(&mut prev.op.conflit, Conflit::Remplacer, tr("Remplacer (les dossiers sont fusionnés)"));
                        ui.radio_value(&mut prev.op.conflit, Conflit::Ignorer, tr("Ignorer ces éléments"));
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        lancer = ui.button(tr("Lancer (Entrée)")).clicked();
                        annuler = ui.button(tr("Annuler (Échap)")).clicked();
                    });
                });
            if lancer || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                cmds.push(Cmd::Confirmer);
            }
            if annuler || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                cmds.push(Cmd::Annuler);
            }
        } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F3)) {
            cmds.push(Cmd::BasculerZoom);
        } else if self.vue == Vue::Panneaux {
            self.clavier(ctx, &mut cmds);
        } else if self.vue == Vue::Zoom && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.focus_zoom_recherche = true;
        } else if let Vue::Document(i) = self.vue {
            if !ctx.wants_keyboard_input() && ctx.input_mut(|k| k.consume_key(Modifiers::COMMAND, Key::W)) {
                cmds.push(Cmd::FermerDocument(i));
            }
        }

        // Barre du haut
        egui::TopBottomPanel::top("barre").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Explorateur")).strong().size(15.0));
                ui.separator();
                ui.toggle_value(&mut self.apercu_visible, tr("Aperçu (F9)"));
                if ui.toggle_value(&mut self.caches, tr("Fichiers cachés (Ctrl+H)")).changed() {
                    for p in &mut self.panneaux {
                        p.onglet().filtrer(self.caches);
                    }
                }
                ui.separator();
                let derniere = self.journal.last().map(|a| trf("Ctrl+Z : annuler la {action}", &[("action", &a.description())])).unwrap_or_else(|| tr("Rien à annuler"));
                if ui.add_enabled(!self.journal.is_empty(), egui::Button::new(tr("Annuler (Ctrl+Z)"))).on_hover_text(derniere).on_disabled_hover_text(tr("Rien à annuler")).clicked() {
                    cmds.push(Cmd::AnnulerDerniere);
                }
                if let (Vue::Zoom, Some(z)) = (self.vue, &mut self.zoom) {
                    ui.separator();
                    let r = ui.add(egui::TextEdit::singleline(&mut self.requete_zoom).hint_text(tr("Rechercher dans le zoom (Ctrl+F puis Entrée)")).desired_width(280.0));
                    if self.focus_zoom_recherche {
                        r.request_focus();
                        self.focus_zoom_recherche = false;
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        z.rechercher(&self.requete_zoom, ctx);
                    }
                    if !self.requete_zoom.is_empty() && ui.small_button(tr("Effacer")).clicked() {
                        self.requete_zoom.clear();
                        z.rechercher("", ctx);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.selectable_label(self.vue == Vue::Reglages, crate::i18n::tr("Réglages")).clicked() {
                        cmds.push(Cmd::ChoisirVue(Vue::Reglages));
                    }
                    if !self.ops.en_cours.is_empty() {
                        ui.spinner();
                        ui.label(trf("{n} opération(s) en cours", &[("n", &self.ops.en_cours.len())]));
                    }
                });
            });
        });

        // Rangée d'onglets : Panneaux, Zoom, puis un onglet par document ouvert.
        egui::TopBottomPanel::top("onglets").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.selectable_label(self.vue == Vue::Panneaux, tr("Panneaux")).clicked() {
                    cmds.push(Cmd::ChoisirVue(Vue::Panneaux));
                }
                let titre_zoom = match &self.zoom {
                    Some(z) => trf("Zoom · {nom}", &[("nom", &fsmodel::nom_court(&z.racine))]),
                    None => tr("Zoom (F3)"),
                };
                if ui.selectable_label(self.vue == Vue::Zoom, titre_zoom).clicked() {
                    cmds.push(Cmd::ChoisirVue(Vue::Zoom));
                }
                if self.zoom.is_some() && ui.small_button("✕").on_hover_text(tr("Fermer la vue zoom")).clicked() {
                    cmds.push(Cmd::FermerZoom);
                }
                if self.reglages_ouverts {
                    ui.separator();
                    if ui.selectable_label(self.vue == Vue::Reglages, crate::i18n::tr("Réglages")).clicked() {
                        cmds.push(Cmd::ChoisirVue(Vue::Reglages));
                    }
                    if ui.small_button("✕").clicked() {
                        self.reglages_ouverts = false;
                        if self.vue == Vue::Reglages {
                            self.vue = Vue::Panneaux;
                        }
                    }
                }
                for (i, d) in self.documents.iter().enumerate() {
                    ui.separator();
                    let r = ui.selectable_label(self.vue == Vue::Document(i), d.titre()).on_hover_text(d.chemin().display().to_string());
                    if r.clicked() {
                        cmds.push(Cmd::ChoisirVue(Vue::Document(i)));
                    }
                    if r.middle_clicked() || ui.small_button("✕").on_hover_text(tr("Fermer (Ctrl+W)")).clicked() {
                        cmds.push(Cmd::FermerDocument(i));
                    }
                }
            });
        });

        // Barre d'état
        egui::TopBottomPanel::bottom("etat").show(ctx, |ui| {
            for e in &self.ops.en_cours {
                let p = e.progres.lock().map(|p| p.clone()).unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&e.titre).small());
                    if p.preparation {
                        ui.spinner();
                        ui.label(RichText::new(tr("préparation…")).small());
                    } else {
                        let f = p.octets_faits as f32 / p.octets_total.max(1) as f32;
                        let texte = format!("{:.0} % · {} / {} · {}", f * 100.0, fsmodel::taille_txt(p.octets_faits), fsmodel::taille_txt(p.octets_total), p.courant);
                        ui.add(egui::ProgressBar::new(f).desired_width(320.0).text(texte));
                    }
                    if ui.small_button(tr("Arrêter")).clicked() {
                        e.arret.store(true, Ordering::Relaxed);
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label(&self.statut);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let aide = if self.vue == Vue::Zoom {
                        tr("Ctrl+F chercher · Ctrl+glisser une tuile vers une autre appli · molette zoomer · glisser se déplacer · clic explorer la tuile (un PDF montre ses pages) · double-clic ouvrir le fichier · clic droit replier le PDF · Échap revenir · Entrée ouvrir dans le panneau · F3 panneaux")
                    } else {
                        tr("Ctrl+F puis Entrée chercher partout · Ctrl+C/X/V · Ctrl+Z annuler · Entrée ouvrir · Retour parent · Tab panneau · F2 renommer · F5 copier · F6 déplacer · F7 dossier · Suppr corbeille · Ctrl+T/W onglets · Ctrl+L adresse · Ctrl+F filtre · F3 zoom")
                    };
                    ui.label(RichText::new(aide).weak().size(11.0));
                });
            });
        });

        // Favoris, lecteurs, actions
        egui::SidePanel::left("favoris").resizable(true).default_width(180.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let courant = self.panneaux[self.actif].onglet_ref().chemin.clone();
                ui.label(RichText::new(tr("FAVORIS")).small().strong().weak());
                for (i, f) in self.config.favoris.iter().enumerate() {
                    let r = ui.selectable_label(courant == f.chemin, &f.nom).on_hover_text(f.chemin.display().to_string());
                    if r.clicked() {
                        cmds.push(Cmd::Aller(self.actif, f.chemin.clone()));
                    }
                    r.context_menu(|ui| {
                        if ui.button(tr("Retirer des favoris")).clicked() {
                            cmds.push(Cmd::RetirerFavori(i));
                            ui.close_menu();
                        }
                    });
                }
                if ui.small_button(tr("+ Ajouter ce dossier")).clicked() {
                    cmds.push(Cmd::AjouterFavori(courant.clone()));
                }
                ui.add_space(10.0);
                ui.label(RichText::new(tr("LECTEURS")).small().strong().weak());
                for l in &self.lecteurs {
                    if ui.selectable_label(courant == *l, l.display().to_string()).clicked() {
                        cmds.push(Cmd::Aller(self.actif, l.clone()));
                    }
                }
                ui.add_space(10.0);
                ui.label(RichText::new(tr("ACTIONS")).small().strong().weak());
                let vise = self.panneaux[self.actif].onglet_ref().courant().map(|e| e.chemin.clone()).unwrap_or(courant.clone());
                for (i, a) in self.config.actions.iter().enumerate() {
                    if ui.button(&a.nom).on_hover_text(format!("{} {}", a.programme, a.arguments.join(" "))).clicked() {
                        cmds.push(Cmd::Action(i, vise.clone()));
                    }
                }

                // Sélection : l'élément cliqué (vue zoom) ou sous le curseur (panneaux), ses infos et ses actions.
                let sel = match self.zoom_affiche() {
                    Some(z) => z.selection(),
                    None => self.panneaux[self.actif].onglet_ref().courant().map(|e| e.chemin.clone()),
                };
                if self.info_sel.as_ref().map(|i| &i.chemin) != sel.as_ref() {
                    self.info_sel = sel.as_deref().and_then(InfoSel::lire);
                }
                ui.add_space(10.0);
                ui.label(RichText::new(tr("SÉLECTION")).small().strong().weak());
                match &self.info_sel {
                    None => {
                        ui.weak(if self.vue == Vue::Zoom { tr("Clique sur une tuile.") } else { tr("Aucun élément.") });
                    }
                    Some(i) => ui_selection(ui, i, &mut cmds),
                }
            });
        });

        // Aperçu
        let courant: Option<Entree> = self.panneaux[self.actif].onglet_ref().courant().cloned();
        if self.apercu_visible && self.vue == Vue::Panneaux {
            self.apercu.maj(courant.as_ref(), &self.vignettes);
            egui::SidePanel::right("apercu").resizable(true).default_width(380.0).show(ctx, |ui| {
                self.apercu.ui(ui, courant.as_ref());
            });
        }

        // Centre : les deux panneaux, la vue zoom, ou un document
        egui::CentralPanel::default().show(ctx, |ui| {
            match self.vue {
                Vue::Zoom => {
                    if let Some(z) = &mut self.zoom {
                        match z.ui(ui) {
                            zoom::Sortie::Rien => {}
                            zoom::Sortie::Ouvrir(p) => {
                                cmds.push(Cmd::Aller(self.actif, p));
                                cmds.push(Cmd::ChoisirVue(Vue::Panneaux));
                            }
                            zoom::Sortie::OuvrirFichier(p) => cmds.push(Cmd::Ouvrir(p)),
                            zoom::Sortie::Glisser(p) => cmds.push(Cmd::Glisser(vec![p])),
                        }
                    }
                    return;
                }
                Vue::Document(i) => {
                    if let Some(d) = self.documents.get_mut(i) {
                        d.ui(ui);
                    }
                    return;
                }
                Vue::Reglages => {
                    let modifie = self.config != self.config_enregistree;
                    match crate::reglages_ui::ui(ui, &mut self.config, modifie) {
                        crate::reglages_ui::Sortie::Rien => {}
                        crate::reglages_ui::Sortie::Enregistrer => {
                            self.statut = match self.config.enregistrer() {
                                Ok(()) => {
                                    self.config_enregistree = self.config.clone();
                                    crate::i18n::tr("Réglages enregistrés.")
                                }
                                Err(e) => format!("{} {e}", crate::i18n::tr("Enregistrement impossible :")),
                            };
                        }
                        crate::reglages_ui::Sortie::Recharger => self.config = self.config_enregistree.clone(),
                        crate::reglages_ui::Sortie::OuvrirFichier => cmds.push(Cmd::Ouvrir(Config::chemin())),
                    }
                    return;
                }
                Vue::Panneaux => {}
            }
            ui.columns(2, |colonnes| {
                for (i, ui) in colonnes.iter_mut().enumerate() {
                    self.rects_panneaux[i] = ui.max_rect();
                    let ctx_p = Contexte {
                        idx: i,
                        actif: self.actif == i,
                        caches: self.caches,
                        config: &self.config,
                    };
                    if ui_panneau(ui, &ctx_p, &mut self.panneaux[i], &mut self.icones, &mut self.adresse[i], &mut self.focus_filtre[i], &mut cmds) {
                        self.actif = i;
                    }
                }
            });
        });

        // Renommage lancé depuis le panneau « Sélection »
        if let Some((chemin, texte, premier)) = &mut self.renommage {
            egui::Window::new(tr("Renommer"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(RichText::new(chemin.display().to_string()).weak().small());
                    let r = ui.add(egui::TextEdit::singleline(texte).desired_width(360.0));
                    if *premier {
                        r.request_focus();
                        *premier = false;
                    }
                    let entree = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Renommer (Entrée)")).clicked() || entree {
                            cmds.push(Cmd::ValiderRenommageFenetre(chemin.clone(), texte.clone()));
                        }
                        if ui.button(tr("Annuler (Échap)")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                            cmds.push(Cmd::AnnulerRenommageFenetre);
                        }
                    });
                });
        }

        // Un éditeur fermé depuis sa barre « modifications non enregistrées » quitte la rangée d'onglets.
        if let Some(i) = self.documents.iter().position(|d| !d.ouvert()) {
            self.retirer_document(i);
        }

        for c in cmds {
            self.executer(ctx, c);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let s = Sauvegarde {
            onglets: [0, 1].map(|i| self.panneaux[i].onglets.iter().map(|o| o.chemin.clone()).collect()),
            actifs: [self.panneaux[0].actif, self.panneaux[1].actif],
            panneau_actif: self.actif,
            apercu: self.apercu_visible,
            caches: self.caches,
        };
        eframe::set_value(storage, eframe::APP_KEY, &s);
    }
}

struct Contexte<'a> {
    idx: usize,
    actif: bool,
    caches: bool,
    config: &'a Config,
}

/// Un panneau : onglets, barre d'adresse, filtre, liste. Renvoie vrai s'il a été cliqué (il devient actif).
fn ui_panneau(
    ui: &mut egui::Ui,
    c: &Contexte,
    pan: &mut Panneau,
    icones: &mut Icones,
    adresse: &mut Option<String>,
    focus_filtre: &mut bool,
    cmds: &mut Vec<Cmd>,
) -> bool {
    let idx = c.idx;
    let mut clique = false;
    let bord = if c.actif { theme::pal().accent } else { theme::pal().bord_panneau };
    egui::Frame::none().stroke(Stroke::new(1.0_f32, bord)).rounding(6.0).inner_margin(6.0).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        // Onglets
        ui.horizontal(|ui| {
            for (i, o) in pan.onglets.iter().enumerate() {
                let r = ui.selectable_label(i == pan.actif, o.titre()).on_hover_text(o.chemin.display().to_string());
                if r.clicked() {
                    cmds.push(Cmd::ChoisirOnglet(idx, i));
                }
                if r.middle_clicked() {
                    cmds.push(Cmd::FermerOnglet(idx, i));
                }
            }
            if ui.small_button("+").on_hover_text(tr("Nouvel onglet (Ctrl+T)")).clicked() {
                cmds.push(Cmd::NouvelOnglet(idx, pan.onglet_ref().chemin.clone()));
            }
        });
        let o = pan.onglet();
        // Adresse
        ui.horizontal(|ui| {
            if ui.small_button("⏴").on_hover_text(tr("Précédent (Alt+←)")).clicked() {
                cmds.push(Cmd::Precedent(idx));
            }
            if ui.small_button("⏵").on_hover_text(tr("Suivant (Alt+→)")).clicked() {
                cmds.push(Cmd::Suivant(idx));
            }
            if ui.small_button("⏶").on_hover_text(tr("Dossier parent (Retour)")).clicked() {
                cmds.push(Cmd::Parent(idx));
            }
            if let Some(txt) = adresse {
                let r = ui.add(egui::TextEdit::singleline(txt).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                r.request_focus();
                if r.lost_focus() {
                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                        cmds.push(Cmd::Aller(idx, PathBuf::from(txt.trim().trim_matches('"'))));
                    }
                    *adresse = None;
                }
            } else {
                let mut morceaux: Vec<&Path> = o.chemin.ancestors().collect();
                morceaux.reverse();
                for (i, m) in morceaux.iter().enumerate() {
                    if i > 0 {
                        ui.label(RichText::new("›").weak());
                    }
                    let nom = fsmodel::nom_court(m);
                    let dernier = i == morceaux.len() - 1;
                    let texte = if dernier { RichText::new(nom).strong() } else { RichText::new(nom) };
                    if ui.add(egui::Label::new(texte).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        cmds.push(Cmd::Aller(idx, m.to_path_buf()));
                    }
                }
                if ui.small_button("✏").on_hover_text(tr("Saisir un chemin (Ctrl+L)")).clicked() {
                    *adresse = Some(o.chemin.display().to_string());
                }
            }
        });
        // Filtre
        if !o.filtre.is_empty() || *focus_filtre {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Filtre")).weak());
                let r = ui.add(egui::TextEdit::singleline(&mut o.filtre).hint_text(tr("le nom contient…")).desired_width(220.0));
                if *focus_filtre {
                    r.request_focus();
                    *focus_filtre = false;
                }
                if r.changed() {
                    o.filtrer(c.caches);
                }
                let entree = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let bouton = ui.small_button(tr("Chercher dans les sous-dossiers")).on_hover_text(tr("Ou Entrée dans le champ. Motifs possibles : *.pdf, devis-202?-*")).clicked();
                if (entree || bouton) && !o.filtre.trim().is_empty() {
                    cmds.push(Cmd::Rechercher(idx, o.filtre.clone()));
                }
            });
        }
        if let Some(r) = &o.recherche {
            ui.horizontal(|ui| {
                if !r.fini {
                    ui.spinner();
                }
                ui.label(RichText::new(r.resume()).small().color(theme::pal().accent));
                if ui.small_button(tr("Quitter la recherche (Échap)")).clicked() {
                    cmds.push(Cmd::QuitterRecherche(idx));
                }
            });
        }
        if let Some(e) = &o.erreur {
            ui.colored_label(theme::pal().danger, e);
        }

        clique |= table(ui, c, o, icones, cmds);

        // Pied : nombre d'éléments et sélection
        let sel_taille: u64 = o.entrees.iter().filter(|e| o.selection.contains(&e.chemin)).map(|e| e.taille).sum();
        let mut pied = trf("{n} élément(s)", &[("n", &o.vis.len())]);
        if !o.selection.is_empty() {
            pied.push_str(&format!(" · {}", trf("{n} sélectionné(s) · {taille}", &[("n", &o.selection.len()), ("taille", &fsmodel::taille_txt(sel_taille))])));
        }
        ui.label(RichText::new(pied).weak().small());
    });
    clique
}

fn table(ui: &mut egui::Ui, c: &Contexte, o: &mut Onglet, icones: &mut Icones, cmds: &mut Vec<Cmd>) -> bool {
    let idx = c.idx;
    let mut clic: Option<(usize, Modifiers)> = None;
    let mut double = false;
    let mut droit: Option<usize> = None;
    let mut glisser: Option<usize> = None;
    let selection_vec: Vec<PathBuf> = o.cibles();
    let modifs = ui.input(|i| i.modifiers);
    let ctx = ui.ctx().clone();
    let hauteur_pied = 22.0;

    ui.push_id(("table", idx), |ui| {
        let hauteur_max = ui.available_height() - hauteur_pied;
        let mut t = TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .sense(Sense::click_and_drag())
            .cell_layout(Layout::left_to_right(Align::Center))
            .max_scroll_height(hauteur_max)
            .column(Column::remainder().at_least(160.0).clip(true))
            .column(Column::exact(78.0))
            .column(Column::exact(62.0))
            .column(Column::initial(125.0).at_least(70.0).clip(true));
        if o.defiler {
            t = t.scroll_to_row(o.curseur, None);
            o.defiler = false;
        }
        t.header(20.0, |mut h| {
            h.col(|ui| {
                ui.strong(tr("Nom"));
            });
            h.col(|ui| {
                ui.strong(tr("Taille"));
            });
            h.col(|ui| {
                ui.strong(tr("Âge"));
            });
            h.col(|ui| {
                ui.strong(tr("Modifié le"));
            });
        })
        .body(|body| {
            body.rows(22.0, o.vis.len(), |mut row| {
                let i = row.index();
                let e = &o.entrees[o.vis[i]];
                let sel = o.selection.contains(&e.chemin);
                row.set_selected(i == o.curseur && c.actif);
                row.col(|ui| {
                    match icones.get(&ctx, e) {
                        Some(id) => {
                            ui.add(egui::Image::new(egui::load::SizedTexture::new(id, [16.0, 16.0])));
                        }
                        None => {
                            ui.label(RichText::new("■").color(e.famille.couleur()));
                        }
                    }
                    let en_renommage = matches!(&o.renommer, Some((p, _, _)) if *p == e.chemin);
                    if en_renommage {
                        if let Some((chemin, texte, premier)) = &mut o.renommer {
                            let mut sortie = egui::TextEdit::singleline(texte).desired_width(f32::INFINITY).show(ui);
                            if *premier {
                                sortie.response.request_focus();
                                let fin = if e.dossier { texte.chars().count() } else { Path::new(texte.as_str()).file_stem().map(|s| s.to_string_lossy().chars().count()).unwrap_or(0) };
                                sortie.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(fin))));
                                sortie.state.store(ui.ctx(), sortie.response.id);
                                *premier = false;
                            } else if sortie.response.lost_focus() {
                                if ui.input(|i| i.key_pressed(Key::Escape)) {
                                    cmds.push(Cmd::AnnulerRenommage(idx));
                                } else {
                                    cmds.push(Cmd::ValiderRenommage(idx, chemin.clone(), texte.clone()));
                                }
                            }
                        }
                    } else {
                        let mut t = RichText::new(&e.nom);
                        if sel {
                            t = t.color(theme::pal().accent).strong();
                        } else if e.cache {
                            t = t.weak();
                        } else if e.dossier {
                            t = t.color(theme::pal().texte_dossier);
                        }
                        ui.label(t);
                        // En recherche : le dossier où se trouve le résultat.
                        if let (Some(r), Some(parent)) = (&o.recherche, e.chemin.parent()) {
                            let rel = parent.strip_prefix(&r.racine).unwrap_or(parent);
                            if !rel.as_os_str().is_empty() {
                                ui.label(RichText::new(rel.display().to_string()).weak().small());
                            }
                        }
                    }
                });
                row.col(|ui| {
                    if !e.dossier {
                        ui.label(RichText::new(fsmodel::taille_txt(e.taille)).monospace().small());
                    }
                });
                row.col(|ui| {
                    ui.label(RichText::new(fsmodel::age_txt(e.modif)).monospace().strong().small().color(fsmodel::couleur_age(e.modif)));
                });
                row.col(|ui| {
                    ui.label(RichText::new(fsmodel::date_txt(e.modif)).weak().small());
                });
                let r = row.response();
                if r.drag_started() {
                    glisser = Some(i);
                }
                if r.clicked() {
                    clic = Some((i, modifs));
                }
                if r.double_clicked() {
                    clic = Some((i, Modifiers::NONE));
                    double = true;
                }
                if r.secondary_clicked() {
                    droit = Some(i);
                }
                let cibles = if sel { selection_vec.clone() } else { vec![e.chemin.clone()] };
                let est_dossier = e.dossier;
                r.context_menu(|ui| menu_contextuel(ui, idx, &cibles, est_dossier, c.config, cmds));
            });
        });
    });

    let mut clique = false;
    if let Some((i, m)) = clic {
        clique = true;
        if m.command {
            o.basculer_selection(i);
            o.curseur = i;
            o.ancre = i;
        } else if m.shift {
            o.curseur = i;
            o.selectionner_plage();
        } else {
            o.curseur = i;
            o.ancre = i;
            o.selection.clear();
        }
    }
    if let Some(i) = droit {
        clique = true;
        let p = o.vis.get(i).map(|&j| o.entrees[j].chemin.clone());
        if p.is_some_and(|p| !o.selection.contains(&p)) {
            o.selection.clear();
        }
        o.curseur = i;
    }
    if double {
        cmds.push(Cmd::Activer(idx));
    }
    // Glisser une ligne : vrai glisser-déposer Windows (vers l'autre panneau, l'Explorateur, un mail…).
    if let Some(i) = glisser {
        if let Some(&j) = o.vis.get(i) {
            let p = o.entrees[j].chemin.clone();
            let cibles = if o.selection.contains(&p) { selection_vec.clone() } else { vec![p] };
            cmds.push(Cmd::Glisser(cibles));
        }
    }
    clique
}

fn menu_contextuel(ui: &mut egui::Ui, idx: usize, cibles: &[PathBuf], dossier: bool, config: &Config, cmds: &mut Vec<Cmd>) {
    let un = cibles.len() == 1;
    let mut bouton = |ui: &mut egui::Ui, texte: String, cmd: Cmd| {
        if ui.button(texte).clicked() {
            cmds.push(cmd);
            ui.close_menu();
        }
    };
    if un {
        bouton(ui, tr("Ouvrir"), Cmd::Activer(idx));
        if !dossier {
            bouton(ui, tr("Ouvrir avec…"), Cmd::OuvrirAvecChoix(cibles[0].clone()));
        }
    }
    for (i, a) in config.actions.iter().enumerate() {
        if un && ((dossier && a.dossiers) || (!dossier && a.fichiers)) {
            bouton(ui, a.nom.clone(), Cmd::Action(i, cibles[0].clone()));
        }
    }
    ui.separator();
    bouton(ui, tr("Copier vers l'autre panneau    F5"), Cmd::CopierVers(cibles.to_vec(), idx));
    bouton(ui, tr("Déplacer vers l'autre panneau  F6"), Cmd::DeplacerVers(cibles.to_vec(), idx));
    if un {
        bouton(ui, tr("Renommer    F2"), Cmd::Renommer(idx, cibles[0].clone()));
    }
    bouton(ui, tr("Mettre à la corbeille    Suppr"), Cmd::Corbeille(cibles.to_vec(), idx));
    bouton(ui, tr("Copier le chemin    Ctrl+Maj+C"), Cmd::CopierChemin(cibles.to_vec()));
    if un && dossier {
        bouton(ui, tr("Ajouter aux favoris"), Cmd::AjouterFavori(cibles[0].clone()));
    }
    bouton(ui, tr("Nouveau dossier ici    F7"), Cmd::NouveauDossier(idx));
    ui.separator();
    bouton(ui, tr("Plus d'options Windows…"), Cmd::MenuWindows(cibles.to_vec()));
}

/// Le panneau « Sélection » : infos de l'élément et ce qu'on peut en faire.
fn ui_selection(ui: &mut egui::Ui, i: &InfoSel, cmds: &mut Vec<Cmd>) {
    ui.add(egui::Label::new(RichText::new(fsmodel::nom_court(&i.chemin)).strong()).wrap());
    let ext = i.chemin.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let genre = if i.dossier { tr("Dossier") } else { format!("{} · .{ext}", Famille::depuis_ext(&ext).nom_affiche()) };
    egui::Grid::new("infos_selection").num_columns(2).spacing([8.0, 2.0]).show(ui, |ui| {
        let ligne = |ui: &mut egui::Ui, k: String, v: String| {
            ui.label(RichText::new(k).weak().small());
            ui.label(RichText::new(v).small());
            ui.end_row();
        };
        ligne(ui, tr("Type"), genre);
        match i.elements {
            Some(n) => ligne(ui, tr("Contenu"), trf("{n} élément(s)", &[("n", &n)])),
            None => ligne(ui, tr("Taille"), fsmodel::taille_txt(i.taille)),
        }
        ligne(ui, tr("Créé"), fsmodel::date_txt(i.cree));
        ligne(ui, tr("Modifié"), format!("{}  {}", fsmodel::date_txt(i.modifie), fsmodel::age_txt(i.modifie)));
        ligne(ui, tr("Ouvert"), fsmodel::date_txt(i.accede));
        let mut attributs = Vec::new();
        if i.lecture_seule {
            attributs.push(tr("lecture seule"));
        }
        if i.cache {
            attributs.push(tr("caché"));
        }
        if !attributs.is_empty() {
            ligne(ui, tr("Attributs"), attributs.join(", "));
        }
    });
    ui.add(egui::Label::new(RichText::new(i.chemin.display().to_string()).weak().small()).wrap());
    ui.add_space(4.0);
    let c = &i.chemin;
    let mut bouton = |ui: &mut egui::Ui, texte: String, cmd: Cmd| {
        if ui.add(egui::Button::new(texte).min_size(egui::vec2(ui.available_width(), 0.0))).clicked() {
            cmds.push(cmd);
        }
    };
    if !i.dossier {
        bouton(ui, tr("Ouvrir"), Cmd::Ouvrir(c.clone()));
        bouton(ui, tr("Ouvrir avec…"), Cmd::OuvrirAvecChoix(c.clone()));
    }
    bouton(ui, tr("Renommer"), Cmd::RenommerFenetre(c.clone()));
    bouton(ui, tr("Copier le chemin"), Cmd::CopierChemin(vec![c.clone()]));
    bouton(ui, tr("Afficher dans l'Explorateur Windows"), Cmd::AfficherDansExplorateur(c.clone()));
    bouton(ui, tr("Propriétés"), Cmd::Proprietes(c.clone(), None));
    bouton(ui, tr("Sécurité (droits d'accès)"), Cmd::Proprietes(c.clone(), Some("Sécurité")));
    bouton(ui, tr("Plus d'options Windows…"), Cmd::MenuWindows(vec![c.clone()]));
    ui.add_space(4.0);
    if ui
        .add(egui::Button::new(RichText::new(tr("Mettre à la corbeille")).color(theme::pal().danger)).min_size(egui::vec2(ui.available_width(), 0.0)))
        .clicked()
    {
        cmds.push(Cmd::CorbeilleSelection(c.clone()));
    }
}
