# Abysse

*[English version](README.md)*

Un explorateur de fichiers pour Windows, construit autour d'une **vue à zoom infini** : chaque dossier est une
tuile, et on plonge dans son disque en zoomant plutôt qu'en cliquant. À côté, un explorateur **double panneau**
classique avec onglets, aperçus, visionneuse PDF et éditeur de texte intégrés, et tout ce qu'on attend d'un
gestionnaire de fichiers.

Écrit en Rust avec [egui](https://github.com/emilk/egui). Windows 10 et 11.

> Première version. Elle sert au quotidien, mais il reste des angles à arrondir. Retours et contributions bienvenus.

## Ce qu'il sait faire

**Vue zoom (F3)**
- Tes dossiers en grille de tuiles, toutes de la même taille, sur un plan qu'on zoome sans limite.
- Plus on zoome, plus on en voit : des blocs de couleur, puis les noms, puis les miniatures, puis les pages d'un PDF.
- Les dossiers sont lus à la demande, en arrière-plan : le zoom reste instantané même sur un disque énorme.
- Les fichiers sont regroupés par type dans chaque dossier.
- **Couleurs d'âge** : chaque élément prend une couleur selon sa dernière modification, sur une échelle continue
  (aujourd'hui, cette semaine, ce mois… un an et plus), écrite `3 MIN`, `1 H`, `2 J`, `4 S`.
- Clic sur une tuile pour l'explorer, double-clic pour l'ouvrir. Clic sur un PDF de plusieurs pages pour les étaler.
- Mini-carte, recherche qui éclaire les tuiles trouvées, mise à jour en direct quand des fichiers changent.

**Explorateur double panneau**
- Deux panneaux à onglets, tout au clavier, recherche par frappe, filtre, recherche dans les sous-dossiers
  (`*.pdf`, `facture-202?-*`).
- Copies et déplacements en arrière-plan, avec barre de progression, bouton d'arrêt et choix en cas de conflit
  (garder les deux, remplacer, ignorer). Les dates de modification sont conservées.
- **Annuler (Ctrl+Z)** : renommage, copie, déplacement, nouveau dossier, et même mise à la corbeille.
- Presse-papiers Windows (Ctrl+C / Ctrl+X / Ctrl+V) et glisser-déposer, compatibles avec l'Explorateur et les autres
  applis.
- Icônes Windows, vrai menu clic droit de Windows, fenêtres Propriétés et Sécurité.

**Ouvrir les fichiers**
- **Visionneuse PDF** intégrée (défilement continu, zoom, aller à la page) et **éditeur de texte** avec coloration
  du code, ouverts dans des onglets.
- Règles « ouvrir avec » par extension : outil intégré, n'importe quelle appli configurée, ou l'appli de Windows.

**À ta façon**
- Un écran **Réglages** : langue, thème sombre ou clair, couleur d'accent, taille de l'interface, couleur de chaque
  type de fichier, échelle d'âge, seuils de la vue zoom, favoris, applis, règles et actions perso.
- Tout se trouve aussi dans un simple fichier `config.toml`.
- Des actions perso dans le clic droit : « Ouvrir dans VS Code », « Terminal ici », ou la commande de ton choix.

## Installer

Pas encore d'installateur. Pour compiler :

1. Installer [Rust](https://rustup.rs) (stable).
2. Cloner ce dépôt, puis :
   ```
   cargo build --release
   ```
3. Lancer `target\release\abysse.exe`.

## Raccourcis

| Touches | Action |
|---|---|
| Entrée / Retour arrière | Ouvrir / dossier parent |
| Tab | Changer de panneau |
| Ctrl+T, Ctrl+W | Nouvel onglet, fermer l'onglet |
| Ctrl+F, puis Entrée | Filtrer, puis chercher dans tous les sous-dossiers |
| Ctrl+C, Ctrl+X, Ctrl+V | Copier, couper, coller (presse-papiers Windows) |
| F5, F6 | Copier, déplacer vers l'autre panneau |
| F2, F7, Suppr | Renommer, nouveau dossier, mettre à la corbeille |
| Ctrl+Z | Annuler |
| F3 | Vue zoom |
| F9 | Colonne d'aperçu |
| Ctrl+H | Fichiers cachés |
| Ctrl+L | Saisir un chemin |

Dans la vue zoom : molette pour zoomer, glisser pour se déplacer, clic pour explorer, double-clic pour ouvrir, clic
droit pour replier un PDF, Ctrl+glisser une tuile vers une autre appli, Échap pour revenir.

## Configuration

Ouvre **Réglages** (en haut à droite), ou modifie directement `%APPDATA%\abysse\config.toml`. Principales sections :

| Section | Contenu |
|---|---|
| `[reglages]` | Langue, thème, couleur d'accent, taille de l'interface, dossiers de départ, couleurs des types, extensions supplémentaires par type, échelle d'âge, réglages de la vue zoom et de la recherche |
| `[[favoris]]` | Dossiers favoris (colonne de gauche) |
| `[[applis]]` | Applis qui peuvent ouvrir des fichiers : nom, programme, arguments (`{chemin}` = le fichier) |
| `[[ouvrir_avec]]` | Quelles extensions s'ouvrent avec quoi (`integre` = outil intégré, `windows` = appli de Windows, ou un nom d'appli) |
| `[[actions]]` | Actions perso : programme et arguments (`{chemin}` = l'élément, `{dossier}` = son dossier) |
| `bruit` | Noms de dossiers ignorés par la recherche et atténués dans la vue zoom (`node_modules`, `.git`…) |

## Traductions

L'interface existe en français et en anglais. Pour ajouter une langue, copie [`lang/en.toml`](lang/en.toml) dans
`%APPDATA%\abysse\lang\xx.toml` (par exemple `de.toml`), traduis les valeurs, et choisis la langue dans les Réglages.
Les contributions qui ajoutent une langue au dépôt sont bienvenues.

## Contribuer

Voir [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

[GPL-3.0 ou ultérieure](LICENSE). Tu peux utiliser, étudier, modifier et partager Abysse ; les versions modifiées que
tu distribues restent sous la même licence.
