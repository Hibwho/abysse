//! Ce qui est propre à Windows : ouvrir avec l'appli par défaut, icônes système, menu clic droit natif,
//! miniatures fournies par Windows (vidéos, Office, images…), première page des PDF. Sous Linux, des remplacements simples.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

pub struct ImageRgba {
    pub l: usize,
    pub h: usize,
    pub px: Vec<u8>,
    /// Nombre de pages du document (PDF) ; 0 pour une simple image.
    pub pages: u32,
}

/// Miniatures fabriquées sur deux fils dédiés, pour ne pas bloquer l'interface :
/// - les PDF, rendus par le moteur PDF intégré à Windows (Windows ne fournit pas de miniature de PDF tout seul) ;
/// - tout le reste, par les miniatures du Shell (les mêmes que dans l'Explorateur).
pub struct Vignettes {
    tx: Sender<(PathBuf, u32, i32)>,
    tx_pdf: Sender<(PathBuf, u32, i32)>,
    rx: Receiver<(PathBuf, u32, i32, Option<ImageRgba>)>,
}

impl Vignettes {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        let (tx_res, rx) = channel();
        let fil = |sta: bool, rendu: fn(&Path, u32, i32) -> Option<ImageRgba>| {
            let (tx, rx_req) = channel::<(PathBuf, u32, i32)>();
            let (tx_res, ctx) = (tx_res.clone(), ctx.clone());
            std::thread::spawn(move || {
                #[cfg(windows)]
                unsafe {
                    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
                    let _ = CoInitializeEx(None, if sta { COINIT_APARTMENTTHREADED } else { COINIT_MULTITHREADED });
                }
                let _ = sta;
                for (p, page, taille) in rx_req {
                    let img = rendu(&p, page, taille);
                    if tx_res.send((p, page, taille, img)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
            tx
        };
        // Le Shell veut un fil « STA » ; les API asynchrones du moteur PDF sont plus sûres sur un fil « MTA ».
        let tx = fil(true, |p, _page, taille| vignette(p, taille));
        let tx_pdf = fil(false, page_pdf);
        Vignettes { tx, tx_pdf, rx }
    }

    pub fn demander(&self, p: &Path, taille: i32) {
        self.demander_page(p, 0, taille);
    }

    /// Une page précise (PDF) ; pour les autres fichiers, la page est ignorée.
    pub fn demander_page(&self, p: &Path, page: u32, taille: i32) {
        let est_pdf = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
        let _ = if est_pdf { &self.tx_pdf } else { &self.tx }.send((p.to_path_buf(), page, taille));
    }

    /// Miniatures reçues : chemin, page, résolution demandée, image (None si aucune).
    pub fn recues(&self) -> Vec<(PathBuf, u32, i32, Option<ImageRgba>)> {
        self.rx.try_iter().collect()
    }
}

#[cfg(windows)]
pub use win::{executer, icone, menu_windows, ouvrir, page_pdf, proprietes, vignette};

#[cfg(not(windows))]
pub use autre::{executer, icone, menu_windows, ouvrir, page_pdf, proprietes, vignette};

#[cfg(windows)]
mod win {
    use super::ImageRgba;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::path::{Path, PathBuf};
    use windows::core::{Interface, HSTRING, PCSTR, PCWSTR};
    use windows::Win32::Foundation::{HWND, POINT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS, HBITMAP, HDC,
    };
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES};
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        ILFindLastID, IContextMenu, IShellFolder, IShellItemImageFactory, SHBindToParent, SHCreateItemFromParsingName,
        SHGetFileInfoW, SHParseDisplayName, ShellExecuteW, CMF_NORMAL, CMINVOKECOMMANDINFO, SHFILEINFOW, SHGFI_ICON,
        SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES, SIIGBF_BIGGERSIZEOK, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, GetIconInfo, TrackPopupMenuEx, HICON, ICONINFO, SW_SHOWNORMAL,
        TPM_RETURNCMD, TPM_RIGHTBUTTON,
    };

    /// Ouvre avec l'appli par défaut. ShellExecute répond parfois « accès refusé » (code 5) quand l'appli par défaut
    /// est une appli du Store (Edge pour les PDF…) : on passe alors par explorer.exe, qui sait toujours le faire.
    pub fn ouvrir(p: &Path) -> Result<(), String> {
        let chemin = HSTRING::from(p.as_os_str());
        let r = unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED | windows::Win32::System::Com::COINIT_DISABLE_OLE1DDE,
            );
            ShellExecuteW(HWND::default(), &HSTRING::from("open"), &chemin, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL)
        };
        if r.0 as isize > 32 {
            return Ok(());
        }
        std::process::Command::new("explorer.exe")
            .arg(p)
            .spawn()
            .map(|_| ())
            .map_err(|e| crate::i18n::trf("Impossible d'ouvrir {chemin} (code {code}, puis explorer.exe : {erreur})", &[("chemin", &p.display()), ("code", &(r.0 as isize)), ("erreur", &e)]))
    }

    /// Lance un programme avec des arguments. ShellExecute trouve aussi les programmes déclarés à Windows
    /// (« App Paths », comme firefox) ; sinon on essaie `programme.cmd` (cas de VS Code, VSCodium).
    pub fn executer(programme: &str, args: &[String]) -> Result<(), String> {
        let params: Vec<String> = args.iter().map(|a| if a.is_empty() || a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect();
        let r = unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED | windows::Win32::System::Com::COINIT_DISABLE_OLE1DDE,
            );
            ShellExecuteW(HWND::default(), &HSTRING::from("open"), &HSTRING::from(programme), &HSTRING::from(params.join(" ")), PCWSTR::null(), SW_SHOWNORMAL)
        };
        if r.0 as isize > 32 {
            return Ok(());
        }
        use std::os::windows::process::CommandExt;
        const SANS_FENETRE: u32 = 0x0800_0000;
        std::process::Command::new(format!("{programme}.cmd"))
            .args(args)
            .creation_flags(SANS_FENETRE)
            .spawn()
            .map(|_| ())
            .map_err(|_| crate::i18n::trf("« {programme} » introuvable (code {code}) : vérifie l'appli dans la configuration", &[("programme", &programme), ("code", &(r.0 as isize))]))
    }

    /// La fenêtre « Propriétés » de Windows ; `page` ouvre directement un onglet (ex. « Sécurité »).
    pub fn proprietes(hwnd: Option<isize>, p: &Path, page: Option<&str>) -> Result<(), String> {
        use windows::Win32::UI::Shell::{SHObjectProperties, SHOP_FILEPATH};
        let fenetre = HWND(hwnd.unwrap_or(0) as *mut c_void);
        let nom = HSTRING::from(p.as_os_str());
        let ok = unsafe {
            match page {
                Some(pg) => {
                    let pg = HSTRING::from(pg);
                    SHObjectProperties(fenetre, SHOP_FILEPATH, &nom, &pg).as_bool() || SHObjectProperties(fenetre, SHOP_FILEPATH, &nom, PCWSTR::null()).as_bool()
                }
                None => SHObjectProperties(fenetre, SHOP_FILEPATH, &nom, PCWSTR::null()).as_bool(),
            }
        };
        if ok {
            Ok(())
        } else {
            Err(crate::i18n::trf("Impossible d'afficher les propriétés de {chemin}", &[("chemin", &p.display())]))
        }
    }

    /// Petite icône système (16 px). `par_ext` : icône du type de fichier, sans lire le disque (rapide).
    pub fn icone(p: &Path, dossier: bool, par_ext: bool) -> Option<ImageRgba> {
        unsafe {
            let mut info = SHFILEINFOW::default();
            let mut drapeaux = SHGFI_ICON | SHGFI_SMALLICON;
            let (chemin, attrs) = if par_ext {
                drapeaux |= SHGFI_USEFILEATTRIBUTES;
                let ext = p.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
                if dossier {
                    (HSTRING::from("dossier"), FILE_ATTRIBUTE_DIRECTORY)
                } else {
                    (HSTRING::from(format!("x.{ext}")), FILE_ATTRIBUTE_NORMAL)
                }
            } else {
                (HSTRING::from(p.as_os_str()), FILE_FLAGS_AND_ATTRIBUTES(0))
            };
            let r = SHGetFileInfoW(&chemin, attrs, Some(&mut info), size_of::<SHFILEINFOW>() as u32, drapeaux);
            if r == 0 || info.hIcon.is_invalid() {
                return None;
            }
            let img = hicon_rgba(info.hIcon);
            let _ = DestroyIcon(info.hIcon);
            img
        }
    }

    unsafe fn hicon_rgba(icone: HICON) -> Option<ImageRgba> {
        let mut ii = ICONINFO::default();
        GetIconInfo(icone, &mut ii).ok()?;
        let img = bitmap_rgba(ii.hbmColor, Some(ii.hbmMask), false);
        let _ = DeleteObject(ii.hbmColor);
        let _ = DeleteObject(ii.hbmMask);
        img
    }

    unsafe fn bits(hbm: HBITMAP, l: i32, h: i32) -> Option<Vec<u8>> {
        let dc = CreateCompatibleDC(HDC::default());
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: l,
                biHeight: -h, // de haut en bas
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (l * h * 4) as usize];
        let n = GetDIBits(dc, hbm, 0, h as u32, Some(buf.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        (n != 0).then_some(buf)
    }

    /// Convertit un bitmap Windows (BGRA) en RGBA. Sans canal alpha exploitable, on utilise le masque, ou tout opaque.
    /// `premultiplie` : les miniatures arrivent en alpha prémultiplié, les icônes non.
    unsafe fn bitmap_rgba(hbm: HBITMAP, masque: Option<HBITMAP>, premultiplie: bool) -> Option<ImageRgba> {
        if hbm.is_invalid() {
            return None;
        }
        let mut bm = BITMAP::default();
        if GetObjectW(hbm, size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void)) == 0 {
            return None;
        }
        let (l, h) = (bm.bmWidth, bm.bmHeight.abs());
        let mut px = bits(hbm, l, h)?;
        // L'alpha n'est fiable que s'il est cohérent : un pixel d'alpha nul ne doit pas avoir de couleur.
        // Beaucoup de miniatures (PDF notamment) ont un alpha à zéro alors que l'image est bien là : on les rend opaques.
        let (pixels, _) = px.as_chunks::<4>();
        let a_alpha = pixels.iter().any(|p| p[3] != 0) && !pixels.iter().any(|p| p[3] == 0 && (p[0] | p[1] | p[2]) != 0);
        let masque = if a_alpha { None } else { masque.and_then(|m| bits(m, l, h)) };
        let (pixels, _) = px.as_chunks_mut::<4>();
        for (i, p) in pixels.iter_mut().enumerate() {
            p.swap(0, 2);
            if a_alpha && premultiplie && p[3] > 0 && p[3] < 255 {
                let alpha = p[3] as u32;
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255) / alpha).min(255) as u8;
                }
            }
            if !a_alpha {
                p[3] = match &masque {
                    Some(m) if m[i * 4] != 0 => 0,
                    _ => 255,
                };
            }
        }
        Some(ImageRgba { l: l as usize, h: h as usize, px, pages: 0 })
    }

    /// Miniature fournie par Windows (la même que dans l'Explorateur) : PDF, vidéos, Office, images…
    /// Seulement les vraies miniatures : sans miniature, Windows renverrait l'icône générique, qui n'apporte rien.
    pub fn vignette(p: &Path, taille: i32) -> Option<ImageRgba> {
        unsafe {
            let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None).ok()?;
            let hbm = item.GetImage(SIZE { cx: taille, cy: taille }, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY).ok()?;
            let img = bitmap_rgba(hbm, None, true);
            let _ = DeleteObject(hbm);
            img
        }
    }

    /// Une page d'un PDF, rendue par le moteur PDF intégré à Windows 10/11 (Windows.Data.Pdf, celui d'Edge).
    pub fn page_pdf(p: &Path, page: u32, largeur: i32) -> Option<ImageRgba> {
        use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
        use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
        use windows::Storage::StorageFile;
        // Chemin absolu sans le préfixe \\?\ (que l'API de stockage refuse).
        let chemin = std::path::absolute(p).ok()?;
        let fichier = StorageFile::GetFileFromPathAsync(&HSTRING::from(chemin.as_os_str())).ok()?.get().ok()?;
        let doc = PdfDocument::LoadFromFileAsync(&fichier).ok()?.get().ok()?;
        let pages = doc.PageCount().ok()?;
        let page = doc.GetPage(page.min(pages.saturating_sub(1))).ok()?;
        let options = PdfPageRenderOptions::new().ok()?;
        options.SetDestinationWidth(largeur.max(64) as u32).ok()?;
        let flux = InMemoryRandomAccessStream::new().ok()?;
        page.RenderWithOptionsToStreamAsync(&flux, &options).ok()?.get().ok()?;
        let n = flux.Size().ok()? as u32;
        let lecteur = DataReader::CreateDataReader(&flux.GetInputStreamAt(0).ok()?).ok()?;
        lecteur.LoadAsync(n).ok()?.get().ok()?;
        let mut png = vec![0u8; n as usize];
        lecteur.ReadBytes(&mut png).ok()?;
        let img = image::load_from_memory(&png).ok()?.to_rgba8();
        Some(ImageRgba { l: img.width() as usize, h: img.height() as usize, px: img.into_raw(), pages })
    }

    /// Le vrai menu clic droit de Windows (« Plus d'options »), à la position de la souris.
    pub fn menu_windows(hwnd: Option<isize>, chemins: &[PathBuf]) -> Result<(), String> {
        if chemins.is_empty() {
            return Ok(());
        }
        let hwnd = HWND(hwnd.unwrap_or(0) as *mut c_void);
        unsafe {
            let mut pidls: Vec<*mut ITEMIDLIST> = Vec::new();
            for c in chemins {
                let mut p: *mut ITEMIDLIST = std::ptr::null_mut();
                SHParseDisplayName(&HSTRING::from(c.as_os_str()), None, &mut p, 0, None).map_err(|e| e.message())?;
                pidls.push(p);
            }
            let resultat = (|| -> windows::core::Result<()> {
                let parent: IShellFolder = SHBindToParent(pidls[0], None)?;
                let enfants: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| ILFindLastID(*p) as *const ITEMIDLIST).collect();
                let cm: IContextMenu = parent.GetUIObjectOf(hwnd, &enfants, None)?;
                let menu = CreatePopupMenu()?;
                cm.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_NORMAL)?;
                let mut pt = POINT::default();
                GetCursorPos(&mut pt)?;
                let choix = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, pt.x, pt.y, hwnd, None);
                if choix.0 > 0 {
                    let info = CMINVOKECOMMANDINFO {
                        cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                        hwnd,
                        lpVerb: PCSTR((choix.0 - 1) as usize as *const u8),
                        nShow: SW_SHOWNORMAL.0,
                        ..Default::default()
                    };
                    cm.InvokeCommand(&info)?;
                }
                let _ = DestroyMenu(menu);
                let _ = cm.cast::<IContextMenu>();
                Ok(())
            })();
            for p in pidls {
                CoTaskMemFree(Some(p as *const c_void));
            }
            resultat.map_err(|e| e.message())
        }
    }
}

#[cfg(not(windows))]
mod autre {
    use super::ImageRgba;
    use std::path::{Path, PathBuf};

    pub fn ouvrir(p: &Path) -> Result<(), String> {
        std::process::Command::new("xdg-open").arg(p).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    pub fn proprietes(_hwnd: Option<isize>, _p: &Path, _page: Option<&str>) -> Result<(), String> {
        Err(crate::i18n::tr("Propriétés Windows indisponibles sur ce système"))
    }
    pub fn executer(programme: &str, args: &[String]) -> Result<(), String> {
        std::process::Command::new(programme).args(args).spawn().map(|_| ()).map_err(|e| format!("{programme} : {e}"))
    }
    pub fn icone(_p: &Path, _dossier: bool, _par_ext: bool) -> Option<ImageRgba> {
        None
    }
    pub fn vignette(_p: &Path, _taille: i32) -> Option<ImageRgba> {
        None
    }
    pub fn page_pdf(_p: &Path, _page: u32, _largeur: i32) -> Option<ImageRgba> {
        None
    }
    pub fn menu_windows(_hwnd: Option<isize>, _chemins: &[PathBuf]) -> Result<(), String> {
        Err(crate::i18n::tr("Menu Windows indisponible sur ce système"))
    }
}

#[cfg(all(test, windows))]
mod tests {
    /// Un PDF minimal de `pages` pages, chacune avec un rectangle noir (pour vérifier que le rendu n'est pas vide).
    fn pdf_minimal(pages: usize) -> Vec<u8> {
        let mut objets: Vec<String> = Vec::new();
        let enfants: Vec<String> = (0..pages).map(|i| format!("{} 0 R", 3 + i)).collect();
        objets.push("<< /Type /Catalog /Pages 2 0 R >>".into());
        objets.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", enfants.join(" "), pages));
        for i in 0..pages {
            objets.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Contents {} 0 R >>", 3 + pages + i));
        }
        for _ in 0..pages {
            let flux = "0 0 0 rg 20 20 160 260 re f";
            objets.push(format!("<< /Length {} >>\nstream\n{}\nendstream", flux.len(), flux));
        }
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut positions = Vec::new();
        for (i, o) in objets.iter().enumerate() {
            positions.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
        }
        let xref = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objets.len() + 1).as_bytes());
        for p in positions {
            pdf.extend(format!("{p:010} 00000 n \n").as_bytes());
        }
        pdf.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objets.len() + 1).as_bytes());
        pdf
    }

    #[test]
    fn rendu_pdf() {
        let dossier = std::env::temp_dir().join(format!("abysse-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dossier).unwrap();
        let pdf = dossier.join("essai.pdf");
        std::fs::write(&pdf, pdf_minimal(2)).unwrap();
        let img = super::page_pdf(&pdf, 0, 300).expect("le moteur PDF de Windows doit rendre la première page");
        assert_eq!(img.pages, 2);
        assert_eq!(img.l, 300);
        assert!(img.h > 400, "page au format portrait");
        assert!(img.px.chunks_exact(4).any(|p| p[0] < 50), "le rectangle noir doit être dessiné");
        assert!(super::page_pdf(&pdf, 1, 300).is_some(), "la deuxième page doit aussi se rendre");
        std::fs::remove_dir_all(dossier).unwrap();
    }
}
