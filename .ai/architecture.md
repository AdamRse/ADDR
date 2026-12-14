# Architecture

## Principe
- **Pas de module noyau.** Le pilote noyau générique (`hid-generic`) garde la souris fonctionnelle. ADDR communique avec elle via `/dev/hidraw*` (commandes de configuration) et `evdev`/`uinput` (remappage logiciel).
- **Matériel d'abord** : tout ce que la souris sait stocker (DPI, RGB, remaps simples) est écrit dans sa mémoire interne.
- **Démon dormant `addrd`** (service systemd utilisateur), seulement pour ce que la souris ne sait pas faire : changer de Loadout selon la fenêtre active, macros, actions inconnues du firmware. Il est bloqué sur des événements (udev, D-Bus, evdev) : 0 % CPU au repos. Budget : < 5 Mo de RSS, 1 thread principal.
- Si on démontre qu'un besoin peut se passer du démon, on le retire de ce chemin.

## Stack
| Rôle | Crate |
|---|---|
| HID | `hidapi` (feature `linux-native`, sans libusb, ouvert par chemin sans énumération — D16) |
| Entrées/injection | `evdev` (lecture, grab, uinput) |
| Layout clavier | `xkbcommon` |
| Sérialisation | `serde` + `toml` |
| CLI | `clap` (derive) |
| IPC | `zbus` 6, backend tokio (D-Bus de session et système) ; contrat dans `addr-ipc` |
| Async (démon) | `tokio`, runtime `current_thread`, features minimales |
| Hotplug | `udev` (moniteur netlink dans un `AsyncFd` tokio ; déjà tiré par `hidapi`) |
| Appels système | `libc` (constantes seulement, D45) |
| GUI | `slint` (winit + rendu logiciel, D54), `slint-build` (compilation des `.slint`, traductions intégrées), `inotify` (surveillance des fichiers, D58) |
| Erreurs | `thiserror` (libs), `anyhow` (bins) |
| Logs | `log` + `env_logger` |
| Chemins | `directories` (XDG) |

Ajouter une dépendance : vérifier son poids et la justifier dans `history/decisions.md`. Les renvois `D<n>` de ce fichier y pointent (`grep '^- D<n> '`).

## Structure
```
Cargo.toml              # workspace + profil release
crates/
  addr-core/          # modèle (Loadout, Binding, Action), validation, stockage, import/export. Aucune I/O matérielle.
  addr-device/        # registre MODELS ; protocoles `nxp` (1b8b) et `bragi` (1be3). Nouvelle souris = entrée de MODELS.
  addr-input/         # remap/ : grab evdev, uinput ; layout/ : keymap (xkbcommon), labels, detect (D-Bus KDE…)
  addr-ipc/           # contrat D-Bus de `addrd` (noms, proxy client) partagé par cli/gui
  addr-daemon/        # bin `addrd` : hotplug, D-Bus, moteur de remap, détection de fenêtre
  addr-cli/           # bin `addr`
  addr-gui/           # bin `addr-gui` (Slint) : ui/ (.slint), lang/ (.po), src/ (thème, i18n, client)
packaging/              # udev/, systemd/ (unit utilisateur, `@BINDIR@`), kwin/ (script intégré à addrd), gnome/ (extension Shell), desktop/ (.desktop + metainfo AppStream), deb/ (control `@…@`, postinst/prerm/postrm, copyright)
images/                 # logos/ : originaux (sources, non embarqués) ; icons/ : versions réduites utilisées par la GUI et le paquet (`scripts/resize-images.sh`, D72)
scripts/                # check.sh (fmt + clippy + tests) ; protocols/ (tests matériels guidés, créé au besoin) ; build-deb.sh / test-deb.sh (paquet, D64–D67) ; développement : install.sh (sudo : udev), install-user.sh / uninstall-user.sh (binaires + service)
```
Dépendances : `core` ← `device`, `input` ← `daemon`, `cli`, `gui` ; `ipc` ← `daemon`, `cli`, `gui`. `core` ne dépend de rien de spécifique au système. La GUI et la CLI parlent au démon par D-Bus quand il tourne, sinon elles utilisent directement `core` et `device`.

## Démon `addrd`
- Un thread : `main` attend avec `select!` la socket udev, la sortie de veille (`sleep` : signal logind `PrepareForSleep`, bus système), les signaux (SIGHUP = reload, SIGTERM/SIGINT = arrêt) et les `Request` du remap ; zbus, les lecteurs de boutons et les séquences sont des tâches du même runtime (timers tokio activés).
- `hotplug` : chaque événement hidraw/`eventN` relit sysfs ; souris **prête** = nœuds commande, réponse et « Keyboard » présents **et** initialisés par udev (droits posés). `presence` ne retient que les transitions (clé = bus:numéro USB + série).
- `daemon::Daemon` : Loadout actif, attache/applique/libère ; `dbus::Service` le possède et l'expose ; la boucle d'événements y accède via `InterfaceRef::get_mut`.
- `apply::ModelApplier` délègue selon `Model::protocol` : `RemapApplier` (NXP) ou `apply_bragi::BragiApplier` (Bragi : mode matériel si seuls des latéraux sont remappés, sinon mode logiciel avec paliers tenus par `dpi_bragi`). `apply::fixed_buttons` = boutons non remappables d'un modèle, propriété D-Bus `FixedButtons` (grisés dans la GUI).
- `apply::Applier` : `attach` → (`set_polling_rate` → `apply`) n fois → `detach` (doit tout libérer et rétablir les réglages d'origine, appelé au débranchement et à l'arrêt) ; `request` exécute les actions DPI. Implémenté par `RemapApplier` : choisit le mode d'interception (`Plan`, D38), crée le moteur et les périphériques virtuels à la demande, puis applique l'éclairage du profil si besoin, les DPI, puis les couleurs.
- `remap::Engine` (logique pure, testée avec un faux `InputSink` et une horloge simulée) : bouton appuyé/relâché → touches, clics, séquences (`remap::sequence`), ou `Request` (DPI, Loadout) renvoyée par canal à la boucle principale. `remap::native` : codes émis par la souris et comportement d'origine de chaque bouton.
- Sources des boutons : `addr_input::remap::GrabbedKeys` (nœud « Keyboard », mode matériel) ou `corsair::CorsairReports` (rapport `0x03` de hidraw0, mode logiciel). Sortie : `addr_input::remap::VirtualInput` (uinput).
- `window` : trait `WindowWatcher` (`detect`, `start`, `stop`) et registre `backends()` ; le premier qui convient démarre. `window::kwin` charge le script KWin par D-Bus (D50) et le recharge si KWin redémarre ; `window::gnome` active l'extension `packaging/gnome/` (`org.gnome.Shell.Extensions`) ; `window::hyprland` lit `.socket2.sock`, `window::sway` l'IPC i3 (arbre relu à la fermeture de la fenêtre active). Aucun backend au démarrage : `window::wait_and_start` attend par inotify un socket dans `$XDG_RUNTIME_DIR` (`wayland-N`, `hypr`, `sway-ipc.*`) puis réessaie (D85). Un backend signale la fenêtre par l'appel D-Bus `WindowActivated` ou par le canal `WindowSender` (boucle principale). `Daemon::on_window` choisit le Loadout (`addr_core::WindowRules`, D51 ; repli `fallback_loadout` en quittant une fenêtre à règle) et renvoie `true` s'il change ; `dbus::Service::on_window` montre alors la bulle de `notify::Notifier` (`org.freedesktop.Notifications`, tâche détachée) si `notifications` est actif. Règles, noms, repli et notifications sont relus au chargement et à chaque `reload`.
- `rgb::Rgb` : couleurs du Loadout (D62 ; résolues par `Daemon` avec les couleurs enregistrées dans la souris, `Applier::stored_lighting`, D78), écrites seulement si elles changent, en mode logiciel des boutons (D76) ; `rgb::save_stored` pour `Applier::save_lighting` ; `needs_profile` demande à `RemapApplier` un `07 04 01` (retour à l'éclairage du profil, mode logiciel rétabli ensuite) ; `hardware_reset` après tout `07 04 01`.
- `dpi::Dpi` : réglages `[dpi]` du Loadout (relevé des réglages d'origine, écriture des seules différences, `hardware_reset` après `07 04 01`) et actions DPI des boutons ; valeurs actives uniquement (D46). Appliqué après le remap dans `RemapApplier::apply`.
- Polling rate : `Applier::set_polling_rate` avant chaque `apply` ; `true` = la souris se reconnecte, le Loadout attend le rebranchement (D47).
- API D-Bus (session) : service `io.github.adamrse.Addr`, objet `/io/github/adamrse/Addr`, interface `io.github.adamrse.Addr1` : `SetActiveLoadout(s)`, `Reload()`, `WindowActivated(ss)` (classe, nom), propriétés `ActiveLoadout`, `ActiveWindow` (`(ss)`), `WindowBackend`, `MouseConnected`, `FixedButtons` (`as`), `Version` (`PropertiesChanged`). Nouvelle méthode = ajout dans `addr-ipc` et `dbus.rs`.
- Clients : `addr loadout use` passe par `SetActiveLoadout` si le démon tourne ; les autres modifications de fichiers appellent `Reload` (sans effet s'il est absent).
- Logs : `journalctl --user -u addrd` ; `RUST_LOG=debug` pour le détail.

## GUI `addr-gui`
- Thread principal : boucle d'événements Slint (redessin seulement sur événement ; `run_event_loop_until_quit`, la fenêtre peut être cachée). Thread `addr-gui-client` : runtime tokio, une seule boucle `select!` (bus s'il existe, inotify, layout KDE, préférence clair/sombre, icône et instance, dialogue de fichiers, commandes) ; toute écriture de fichier passe par lui (D57, D59).
- `ui/state.slint` : globals partagés avec Rust (`Status`, `Loadouts`, `Buttons`, `Editor`, `Keyboard`) et leurs structures. `ui/app.slint` : fenêtre, barre latérale, barre d'état, bandeaux (erreur, information) ; réexporte les globals. `ui/theme.slint` : `global Theme`. `ui/widgets.slint` : composants de base (Button, Icon, Separator, Select, StatusDot, TextField, CheckBox, IconButton, Modal…). `ui/pages/registry.slint` : registre des pages (`Pages.all` + `PageHost`) ; `pages/loadouts.slint`, `pages/buttons.slint` (+ `mouse.slint` schéma, `editor.slint` éditeur, `keyboard.slint` clavier visuel, `names.slint` textes partagés), `pages/lighting.slint` (page RGB, global `Rgb`), `pages/dpi.slint` (page DPI, global `Dpi`). `pages/placeholder.slint` : page vide pour les futures pages. `pages/settings.slint` : Réglages (global `Settings`), hors registre, ouverts par l'engrenage (`AppWindow.settings-open`).
- `src/theme.rs` (`addr_core::Theme` → `global Theme`), `src/i18n.rs` (langue), `src/client.rs` (client D-Bus, repli `Store`, `Snapshot`/`Update`/`Command`), `src/status.rs` (mises à jour → `Status`, puis `pages`), `src/pages.rs` (globals des pages ↔ commandes, état du thread Slint), `src/edit.rs` (modifications de Loadouts, testées), `src/editor.rs` (brouillon d'un binding ↔ `Action`), `src/lighting.rs` (zones affichées, palette, saisie de la page RGB), `src/dpi.rs` (saisie et modifications de la section `[dpi]`, page DPI), `src/picture.rs` (images de profil : décodage PNG/JPEG, carré de 128 px, PNG), `src/capture.rs` (texte de touche → keycode), `src/keyboard.rs` (géométrie ISO + libellés), `src/portal.rs` (dialogue de fichiers XDG), `src/watch.rs` (inotify), `src/update.rs` (mise à jour depuis les releases GitHub, D74), `src/settings.rs` (Réglages : `Setting` → `Command::SetSetting`, `Update::Config` → global `Settings`, thème et langue à chaud, icône selon `close_to_tray`), `src/appearance.rs` (préférence clair/sombre du portail XDG Settings), `src/autostart.rs` (démarrage automatique : masque/démasque `addr-autostart.target` par le gestionnaire systemd utilisateur, D77), `src/tray.rs` (StatusNotifierItem + `com.canonical.dbusmenu`, icône `images/icons/sidebar-128.png` décodée par `png`), `src/instance.rs` (nom `io.github.adamrse.AddrGui`, méthode `Show()`, vérification au démarrage ; `ADDR_GUI_REPLACE=1` prend la place de l'instance en cours, posé par « Relancer »).
- Données affichées : Rust fournit des identifiants et des détails (`kind = "dpi_shift"`, détail `400`), les phrases sont composées et traduites dans Slint (`names.slint`). Variables de développement : `ADDR_GUI_PAGE` (dont `settings`), `ADDR_GUI_EDIT` (D61), `ADDR_GUI_SNAPSHOT=fichier.png` (capture du rendu puis quitte, `src/snapshot.rs`), `ADDR_GUI_UPDATE_FROM=0.0.1` (vérifie les mises à jour comme si cette version était installée, D74).
- Nouvelle page : composant dans `ui/pages/`, entrée dans `Pages.all`, ligne dans `PageHost`. Nouveau texte : `@tr("…")` en français + entrée dans `lang/en/LC_MESSAGES/addr-gui.po` (test `english_translation_is_complete`, qui liste les fichiers `.slint` : y ajouter tout nouveau fichier). Nouvelle action : variante dans `editor::Kind` (+ `IDS`), entrée dans `names.slint` (`kind`, `summary`, `kinds`), section dans `editor.slint`. Nouveau réglage global : champ de `Config` (core), variante de `settings::Setting`, propriété + callback du global `Settings`, ligne dans `settings.slint`. Nouvelle valeur de thème : champ + `Theme::KEYS` (core), propriété Slint, ligne dans `theme::apply` (test `every_key_is_applied_and_declared`).
- Code généré par Slint exempté des lints du workspace (module `ui`).

## Conventions
- Modules courts, une responsabilité chacun. API publiques documentées (`///` en français).
- Enums `#[non_exhaustive]` pour `Action` et les commandes, `#[serde(tag = "type")]` pour les données sérialisées.
- Fichiers de données versionnés (`schema_version`) avec migration explicite.
- Pas d'allocation ni de log `info` dans les chemins chauds (boucle d'événements souris).
- Commits Conventional Commits en anglais (`feat(core): ...`).

## Workspace
Versions, licence et lints communs dans `[workspace.package]` / `[workspace.lints]` ; chaque crate hérite (`version.workspace = true`, `[lints] workspace = true`). Toute dépendance (interne ou externe) est déclarée dans `[workspace.dependencies]` puis référencée par `nom.workspace = true`, **seulement quand le code l'utilise** (Cargo signale les dépendances inutilisées). Toolchain : rustup stable (`~/.cargo/bin`).

## Profil release
`lto = "fat"`, `codegen-units = 1`, `opt-level = "s"` (D37), `strip = true`, `panic = "abort"`. Profil `daemon` (hérite de release, `opt-level = "z"`) pour `addrd` : `cargo build --profile daemon -p addr-daemon` → `target/daemon/addrd` (D63).

## Installation
| Fichier | Paquet `.deb` | Développement |
|---|---|---|
| Binaires | `/usr/bin` | `~/.local/bin` |
| Règle udev | `/usr/lib/udev/rules.d/70-addr.rules` | `/etc/udev/rules.d/70-addr.rules` (sudo) |
| Service `addrd` + `addr-autostart.target` | `/usr/lib/systemd/user/` (cible activée globalement, D65, D77) | `~/.local/share/systemd/user/` (masquable dans `~/.config`) |
| `.desktop`, icône | `/usr/share/applications`, `/usr/share/icons/hicolor` | `~/.local/share/…` |
| Fiche AppStream | `/usr/share/metainfo` | — |
| Extension GNOME (`addr-window@adamrse.github.io`) | `/usr/share/gnome-shell/extensions/` | `~/.local/share/gnome-shell/extensions/` |
| Désinstallation complète | `/usr/bin/addr-uninstall` | `scripts/uninstall-all.sh` (même script) |
| État de ckb-next coupé | `/var/lib/addr/ckb-next` (postinst → postrm) | — |
Les deux sont exclusives (D66). Nouveau fichier installé : l'ajouter à `build-deb.sh`, à la liste de `test-deb.sh` et à `install-user.sh`/`uninstall-user.sh`.

## Fichiers utilisateur (XDG)
- `~/.config/addr/config.toml` : réglages globaux (`active_loadout`, `fallback_loadout`, `notifications`, `keyboard_layout` manuel, `polling_rate`, `language`, `close_to_tray`, `check_updates` et table `[theme]` de la GUI).
- `~/.config/addr/backups/` : copie automatique avant chaque restauration (`before-restore-<date>.toml`, format `addr_core::backup` : `format = "addr-backup"`, `[config]`, `[loadouts.<id>]`).
- `~/.config/systemd/user/addr-autostart.target` → `/dev/null` : démarrage automatique coupé par l'utilisateur (Réglages).
- `~/.local/share/applications/io.github.adamrse.Addr.desktop` + icône `hicolor/256x256/apps` (PNG) : entrée du menu (installation utilisateur). `app_id` Wayland = `io.github.adamrse.Addr`.
- `$XDG_RUNTIME_DIR/addr-kwin-window.js` : script KWin, le temps que le démon tourne.
- `~/.config/addr/loadouts/<id>.toml` : un fichier par Loadout (export = version canonique du fichier). Accès uniquement via `addr_core::Store` (validation, écriture atomique, « Défaut » garanti).
- Format versionné : `addr_core::format` (`SCHEMA_VERSION`, tableau `MIGRATIONS` vN → vN+1 sur la table TOML brute).
