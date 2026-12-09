//! Presse-papiers de fichiers et glisser-déposer, compatibles avec l'Explorateur Windows et les autres applis.
//! - Ctrl+C / Ctrl+X écrivent la liste de fichiers au format Windows (CF_HDROP + « Preferred DropEffect »).
//! - Ctrl+V lit ce même format : ce qui a été copié dans l'Explorateur se colle ici, et inversement.
//! - Glisser un élément hors de la liste lance un vrai glisser-déposer Windows (vers un mail, le bureau…).

use std::path::PathBuf;

#[cfg(windows)]
pub use win::{curseur_dans_fenetre, ecrire_fichiers, glisser, lire_fichiers, touche_enfoncee, Touche};

#[cfg(not(windows))]
pub use autre::{curseur_dans_fenetre, ecrire_fichiers, glisser, lire_fichiers, touche_enfoncee, Touche};

#[cfg(windows)]
mod win {
    use std::ffi::{c_void, OsString};
    use std::mem::size_of;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{BOOL, HANDLE, HGLOBAL, HWND, POINT};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
        SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::{CF_HDROP, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_SHIFT};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{DragQueryFileW, ILFindLastID, IShellFolder, SHBindToParent, SHDoDragDrop, SHParseDisplayName, DROPFILES, HDROP};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    #[derive(Clone, Copy)]
    pub enum Touche {
        Ctrl,
        Maj,
        Lettre(u8),
    }

    /// État réel d'une touche (egui ne transmet pas Ctrl+V quand le presse-papiers ne contient pas de texte).
    pub fn touche_enfoncee(t: Touche) -> bool {
        let vk = match t {
            Touche::Ctrl => VK_CONTROL,
            Touche::Maj => VK_SHIFT,
            Touche::Lettre(c) => VIRTUAL_KEY(c.to_ascii_uppercase() as u16),
        };
        unsafe { GetKeyState(vk.0 as i32) < 0 }
    }

    fn format_effet() -> u32 {
        unsafe { RegisterClipboardFormatW(&HSTRING::from("Preferred DropEffect")) }
    }

    unsafe fn global(octets: &[u8]) -> windows::core::Result<HGLOBAL> {
        let h = GlobalAlloc(GMEM_MOVEABLE, octets.len())?;
        let p = GlobalLock(h) as *mut u8;
        std::ptr::copy_nonoverlapping(octets.as_ptr(), p, octets.len());
        let _ = GlobalUnlock(h);
        Ok(h)
    }

    pub fn ecrire_fichiers(hwnd: Option<isize>, chemins: &[PathBuf], couper: bool) -> Result<(), String> {
        if chemins.is_empty() {
            return Ok(());
        }
        // DROPFILES suivi des chemins en UTF-16, séparés par des zéros, terminés par un double zéro.
        let mut larges: Vec<u16> = Vec::new();
        for c in chemins {
            larges.extend(c.as_os_str().encode_wide());
            larges.push(0);
        }
        larges.push(0);
        let entete = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, pt: POINT::default(), fNC: BOOL(0), fWide: BOOL(1) };
        let mut octets = unsafe { std::slice::from_raw_parts(&entete as *const DROPFILES as *const u8, size_of::<DROPFILES>()) }.to_vec();
        for u in &larges {
            octets.extend_from_slice(&u.to_le_bytes());
        }
        let effet = if couper { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0 };
        unsafe {
            OpenClipboard(HWND(hwnd.unwrap_or(0) as *mut c_void)).map_err(|e| crate::i18n::trf("Presse-papiers occupé : {erreur}", &[("erreur", &e.message())]))?;
            let r = (|| -> windows::core::Result<()> {
                EmptyClipboard()?;
                let h = global(&octets)?;
                SetClipboardData(CF_HDROP.0 as u32, HANDLE(h.0))?;
                let h2 = global(&effet.to_le_bytes())?;
                SetClipboardData(format_effet(), HANDLE(h2.0))?;
                Ok(())
            })();
            let _ = CloseClipboard();
            r.map_err(|e| crate::i18n::trf("Copie dans le presse-papiers impossible : {erreur}", &[("erreur", &e.message())]))
        }
    }

    /// Les fichiers du presse-papiers, et vrai s'ils ont été coupés (Ctrl+X) plutôt que copiés.
    pub fn lire_fichiers(hwnd: Option<isize>) -> Option<(Vec<PathBuf>, bool)> {
        unsafe {
            IsClipboardFormatAvailable(CF_HDROP.0 as u32).ok()?;
            OpenClipboard(HWND(hwnd.unwrap_or(0) as *mut c_void)).ok()?;
            let r = (|| {
                let h = GetClipboardData(CF_HDROP.0 as u32).ok()?;
                let hd = HDROP(h.0);
                let n = DragQueryFileW(hd, u32::MAX, None);
                let mut chemins = Vec::new();
                for i in 0..n {
                    let len = DragQueryFileW(hd, i, None) as usize;
                    let mut tampon = vec![0u16; len + 1];
                    DragQueryFileW(hd, i, Some(&mut tampon));
                    chemins.push(PathBuf::from(OsString::from_wide(&tampon[..len])));
                }
                let couper = GetClipboardData(format_effet())
                    .ok()
                    .map(|h| {
                        let g = HGLOBAL(h.0);
                        let p = GlobalLock(g) as *const u32;
                        let v = if p.is_null() { 0 } else { *p };
                        let _ = GlobalUnlock(g);
                        v & DROPEFFECT_MOVE.0 != 0
                    })
                    .unwrap_or(false);
                Some((chemins, couper))
            })();
            let _ = CloseClipboard();
            r.filter(|(c, _)| !c.is_empty())
        }
    }

    /// Position de la souris dans la fenêtre, en pixels physiques (pendant un dépôt, egui ne la connaît pas).
    pub fn curseur_dans_fenetre(hwnd: Option<isize>) -> Option<(f32, f32)> {
        let mut pt = POINT::default();
        unsafe {
            GetCursorPos(&mut pt).ok()?;
            ScreenToClient(HWND(hwnd? as *mut c_void), &mut pt).ok().ok()?;
        }
        Some((pt.x as f32, pt.y as f32))
    }

    /// Lance un glisser-déposer Windows avec ces fichiers (bloque jusqu'au dépôt).
    pub fn glisser(hwnd: Option<isize>, chemins: &[PathBuf]) -> Result<(), String> {
        if chemins.is_empty() {
            return Ok(());
        }
        let fenetre = HWND(hwnd.unwrap_or(0) as *mut c_void);
        unsafe {
            let mut pidls: Vec<*mut ITEMIDLIST> = Vec::new();
            for c in chemins {
                let mut p: *mut ITEMIDLIST = std::ptr::null_mut();
                SHParseDisplayName(&HSTRING::from(c.as_os_str()), None, &mut p, 0, None).map_err(|e| e.message())?;
                pidls.push(p);
            }
            let r = (|| -> windows::core::Result<()> {
                let parent: IShellFolder = SHBindToParent(pidls[0], None)?;
                let enfants: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| ILFindLastID(*p) as *const ITEMIDLIST).collect();
                let donnees: IDataObject = parent.GetUIObjectOf(fenetre, &enfants, None)?;
                SHDoDragDrop(fenetre, &donnees, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK)?;
                Ok(())
            })();
            for p in pidls {
                windows::Win32::System::Com::CoTaskMemFree(Some(p as *const c_void));
            }
            let _ = PCWSTR::null();
            r.map_err(|e| e.message())
        }
    }
}

#[cfg(not(windows))]
mod autre {
    use std::path::PathBuf;

    #[derive(Clone, Copy)]
    pub enum Touche {
        Ctrl,
        Maj,
        Lettre(u8),
    }
    pub fn touche_enfoncee(_t: Touche) -> bool {
        false
    }
    pub fn ecrire_fichiers(_hwnd: Option<isize>, _chemins: &[PathBuf], _couper: bool) -> Result<(), String> {
        Err(crate::i18n::tr("Presse-papiers de fichiers indisponible sur ce système"))
    }
    pub fn lire_fichiers(_hwnd: Option<isize>) -> Option<(Vec<PathBuf>, bool)> {
        None
    }
    pub fn curseur_dans_fenetre(_hwnd: Option<isize>) -> Option<(f32, f32)> {
        None
    }
    pub fn glisser(_hwnd: Option<isize>, _chemins: &[PathBuf]) -> Result<(), String> {
        Err(crate::i18n::tr("Glisser vers d'autres applis indisponible sur ce système"))
    }
}

/// Déplacer ou copier lors d'un dépôt ? Comme l'Explorateur : déplacer sur le même disque, copier sinon ;
/// Ctrl force la copie, Maj force le déplacement.
pub fn depot_deplace(sources: &[PathBuf], dest: &std::path::Path) -> bool {
    if touche_enfoncee(Touche::Ctrl) {
        return false;
    }
    if touche_enfoncee(Touche::Maj) {
        return true;
    }
    let disque = |p: &std::path::Path| p.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
    sources.iter().all(|s| disque(s) == disque(dest))
}
