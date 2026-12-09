# Abysse

*[Version française](README.fr.md)*

A file explorer for Windows, built around an **infinite-zoom view**: every folder is a tile, and you dive into your
disk by zooming instead of clicking. Next to it, a classic **dual-pane** explorer with tabs, rich previews, a
built-in PDF viewer and text editor, and everything you expect from a file manager.

Written in Rust with [egui](https://github.com/emilk/egui). Windows 10 and 11.

> Early version. It works day to day, but expect rough edges. Feedback and contributions are welcome.

## Features

**Zoom view (F3)**
- Your folders as a grid of tiles, all the same size, on a plane you can zoom into without limit.
- The deeper you zoom, the more you see: colored blocks, then names, then file thumbnails, then the pages of a PDF.
- Folders are read on demand in the background: zooming stays instant even on a huge drive.
- Files grouped by type inside each folder.
- **Age colors**: each item gets a color from a continuous scale based on its last modification
  (today, this week, this month… one year and more), shown as `3 MIN`, `1 H`, `2 D`, `4 W`.
- Click a tile to explore it, double-click to open it. Click a multi-page PDF to lay out all its pages.
- Mini-map, search that highlights matching tiles, live updates when files change on disk.

**Dual-pane explorer**
- Two panes with tabs, full keyboard navigation, type-ahead, filter, recursive search (`*.pdf`, `invoice-202?-*`).
- Copy and move in the background, with a progress bar, a stop button, and a choice on conflicts
  (keep both, replace, skip). Modification dates are preserved.
- **Undo (Ctrl+Z)** for rename, copy, move, new folder, and even Recycle Bin deletions.
- Windows clipboard (Ctrl+C / Ctrl+X / Ctrl+V) and drag and drop, compatible with File Explorer and other apps.
- Native Windows icons, the real Windows context menu, Properties and Security dialogs.

**Opening files**
- Built-in **PDF viewer** (continuous scrolling, zoom, go to page) and **text editor** with syntax highlighting,
  opened in tabs.
- "Open with" rules per extension: built-in viewer, any app you configure, or the Windows default.

**Make it yours**
- A **Settings** screen: language, dark or light theme, accent color, interface size, colors of each file type,
  age scale, zoom view thresholds, favorites, apps, rules and custom actions.
- Everything is also in a plain `config.toml` file.
- Custom actions in the context menu: "Open in VS Code", "Terminal here", or any command you like.

## Install

There is no installer yet. Build it from source:

1. Install [Rust](https://rustup.rs) (stable).
2. Clone this repository and run:
   ```
   cargo build --release
   ```
3. Launch `target\release\abysse.exe`.

## Keyboard shortcuts

| Keys | Action |
|---|---|
| Enter / Backspace | Open / go to parent folder |
| Tab | Switch pane |
| Ctrl+T, Ctrl+W | New tab, close tab |
| Ctrl+F, then Enter | Filter, then search all subfolders |
| Ctrl+C, Ctrl+X, Ctrl+V | Copy, cut, paste (Windows clipboard) |
| F5, F6 | Copy, move to the other pane |
| F2, F7, Del | Rename, new folder, move to Recycle Bin |
| Ctrl+Z | Undo |
| F3 | Zoom view |
| F9 | Preview column |
| Ctrl+H | Show hidden files |
| Ctrl+L | Type a path |

In the zoom view: mouse wheel to zoom, drag to pan, click to explore, double-click to open, right-click to fold a PDF
back, Ctrl+drag a tile to drag it to another app, Escape to go back.

## Configuration

Open **Settings** (top right), or edit `%APPDATA%\abysse\config.toml` directly. Main sections:

| Section | What it holds |
|---|---|
| `[reglages]` | Language, theme, accent color, interface size, start folders, type colors, extra extensions per type, age scale, zoom view and search settings |
| `[[favoris]]` | Favorite folders (left column) |
| `[[applis]]` | Apps that can open files: name, program, arguments (`{chemin}` = the file) |
| `[[ouvrir_avec]]` | Which extensions open with what (`integre` = built-in, `windows` = Windows default, or an app name) |
| `[[actions]]` | Custom actions: program and arguments (`{chemin}` = item, `{dossier}` = its folder) |
| `bruit` | Folder names skipped by search and dimmed in the zoom view (`node_modules`, `.git`…) |

The configuration keys are in French, the language the project started in. Each one is described in the Settings
screen.

## Translations

The interface is available in French and English. To add a language, copy [`lang/en.toml`](lang/en.toml) to
`%APPDATA%\abysse\lang\xx.toml` (for example `de.toml`), translate the values, and pick the language in Settings.
Pull requests adding a language to the repository are welcome.

## How it works

| File | Role |
|---|---|
| `src/app.rs` | Main window: panes, tabs, commands, dialogs |
| `src/zoom.rs` | Zoom view: grid layout, on-demand loading, thumbnails, search highlights, mini-map |
| `src/panneau.rs` | Pane and tab state: history, selection, filter, search |
| `src/ops.rs`, `src/annuler.rs` | Background copy and move, undo journal |
| `src/shell.rs`, `src/presse.rs` | Windows integration: icons, thumbnails, PDF rendering, context menu, clipboard, drag and drop |
| `src/visionneuse.rs`, `src/editeur.rs`, `src/apercu.rs` | PDF viewer, text editor, preview column |
| `src/config.rs`, `src/theme.rs`, `src/reglages_ui.rs`, `src/i18n.rs` | Configuration, theme, Settings screen, translations |

PDF pages are rendered by the PDF engine built into Windows (`Windows.Data.Pdf`), other thumbnails come from the
Windows shell: nothing extra to install. The code and its comments are in French.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[GPL-3.0-or-later](LICENSE). You may use, study, modify and share Abysse; modified versions you distribute must stay
under the same license.
