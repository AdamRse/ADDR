# Architecture

## Principe
- **Pas de module noyau.** Le pilote noyau générique (`hid-generic`) garde la souris fonctionnelle. ADDR communique avec elle via `/dev/hidraw*` (commandes de configuration) et `evdev`/`uinput` (remappage logiciel).
- **Matériel d'abord** : tout ce que la souris sait stocker (DPI, RGB, remaps simples) est écrit dans sa mémoire interne.
- **Démon dormant `addrd`** (service systemd utilisateur), seulement pour ce que la souris ne sait pas faire : changer de Loadout selon la fenêtre active, macros, actions inconnues du firmware. Il est bloqué sur des événements (udev, D-Bus, evdev) : 0 % CPU au repos. Budget : < 5 Mo de RSS, 1 thread principal.
- Si une étape démontre qu'un besoin peut se passer du démon, on le retire de ce chemin.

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
| GUI | `slint` |
| Erreurs | `thiserror` (libs), `anyhow` (bins) |
| Logs | `log` + `env_logger` |
| Chemins | `directories` (XDG) |

Ajouter une dépendance : vérifier son poids et la justifier dans `decisions.md`.

## Structure
```
Cargo.toml              # workspace + profil release
crates/
  addr-core/          # modèle (Loadout, Binding, Action), validation, stockage, import/export. Aucune I/O matérielle.
  addr-device/        # trait Device + impl Scimitar Elite (protocole HID). Extensible à d'autres souris.
  addr-input/         # remap/ : grab evdev, uinput ; layout/ : keymap (xkbcommon), labels, detect (D-Bus KDE…)
  addr-ipc/           # contrat D-Bus de `addrd` (noms, proxy client) partagé par cli/gui
  addr-daemon/        # bin `addrd` : hotplug, D-Bus, moteur de remap, détection de fenêtre
  addr-cli/           # bin `addr`
  addr-gui/           # bin `addr-gui` (Slint)
packaging/              # udev/, systemd/ (unit utilisateur, `@BINDIR@`), kwin/ (script intégré à addrd), .desktop, futur .deb
scripts/                # install.sh (sudo : udev), install-user.sh / uninstall-user.sh (binaires + service)
```
Dépendances : `core` ← `device`, `input` ← `daemon`, `cli`, `gui` ; `ipc` ← `daemon`, `cli`, `gui`. `core` ne dépend de rien de spécifique au système. La GUI et la CLI parlent au démon par D-Bus quand il tourne, sinon elles utilisent directement `core` et `device`.

## Démon `addrd`
- Un thread : `main` attend avec `select!` la socket udev, les signaux (SIGHUP = reload, SIGTERM/SIGINT = arrêt) et les `Request` du remap ; zbus, les lecteurs de boutons et les séquences sont des tâches du même runtime (timers tokio activés).
- `hotplug` : chaque événement hidraw/`eventN` relit sysfs ; souris **prête** = nœuds commande, réponse et « Keyboard » présents **et** initialisés par udev (droits posés). `presence` ne retient que les transitions (clé = bus:numéro USB + série).
- `daemon::Daemon` : Loadout actif, attache/applique/libère ; `dbus::Service` le possède et l'expose ; la boucle d'événements y accède via `InterfaceRef::get_mut`.
- `apply::Applier` : `attach` → (`set_polling_rate` → `apply`) n fois → `detach` (doit tout libérer et rétablir les réglages d'origine, appelé au débranchement et à l'arrêt) ; `request` exécute les actions DPI. Implémenté par `RemapApplier` : choisit le mode d'interception (`Plan`, D38), crée le moteur et les périphériques virtuels à la demande, puis applique les DPI. L'étape 10 l'étendra (RGB).
- `remap::Engine` (logique pure, testée avec un faux `InputSink` et une horloge simulée) : bouton appuyé/relâché → touches, clics, séquences (`remap::sequence`), ou `Request` (DPI, Loadout) renvoyée par canal à la boucle principale. `remap::native` : codes émis par la souris et comportement d'origine de chaque bouton.
- Sources des boutons : `addr_input::remap::GrabbedKeys` (nœud « Keyboard », mode matériel) ou `corsair::CorsairReports` (rapport `0x03` de hidraw0, mode logiciel). Sortie : `addr_input::remap::VirtualInput` (uinput).
- `window` : trait `WindowWatcher` (`detect`, `start`, `stop`) et registre `backends()` ; le premier qui convient démarre. `window::kwin` charge le script KWin par D-Bus (D50) et le recharge si KWin redémarre. Un backend signale la fenêtre par l'appel D-Bus `WindowActivated` ou par le canal `WindowSender` (boucle principale). `Daemon::on_window` choisit le Loadout (`addr_core::WindowRules`, D51).
- `dpi::Dpi` : réglages `[dpi]` du Loadout (relevé des réglages d'origine, écriture des seules différences, `hardware_reset` après `07 04 01`) et actions DPI des boutons ; valeurs actives uniquement (D46). Appliqué après le remap dans `RemapApplier::apply`.
- Polling rate : `Applier::set_polling_rate` avant chaque `apply` ; `true` = la souris se reconnecte, le Loadout attend le rebranchement (D47).
- API D-Bus (session) : service `io.github.adamrse.Addr`, objet `/io/github/adamrse/Addr`, interface `io.github.adamrse.Addr1` : `SetActiveLoadout(s)`, `Reload()`, `WindowActivated(ss)` (classe, nom), propriétés `ActiveLoadout`, `ActiveWindow` (`(ss)`), `WindowBackend`, `MouseConnected`, `Version` (`PropertiesChanged`). Nouvelle méthode = ajout dans `addr-ipc` et `dbus.rs`.
- Clients : `addr loadout use` passe par `SetActiveLoadout` si le démon tourne ; les autres modifications de fichiers appellent `Reload` (sans effet s'il est absent).
- Logs : `journalctl --user -u addrd` ; `RUST_LOG=debug` pour le détail.

## Conventions
- Modules courts, une responsabilité chacun. API publiques documentées (`///` en français).
- Enums `#[non_exhaustive]` pour `Action` et les commandes, `#[serde(tag = "type")]` pour les données sérialisées.
- Fichiers de données versionnés (`schema_version`) avec migration explicite.
- Pas d'allocation ni de log `info` dans les chemins chauds (boucle d'événements souris).
- Branches `stage/NN-slug`. Commits Conventional Commits en anglais (`feat(core): ...`).

## Workspace
Versions, licence et lints communs dans `[workspace.package]` / `[workspace.lints]` ; chaque crate hérite (`version.workspace = true`, `[lints] workspace = true`). Toute dépendance (interne ou externe) est déclarée dans `[workspace.dependencies]` puis référencée par `nom.workspace = true`, **seulement quand le code l'utilise** (Cargo signale les dépendances inutilisées). Toolchain : rustup stable (`~/.cargo/bin`).

## Profil release
`lto = "fat"`, `codegen-units = 1`, `opt-level = "s"` (D37), `strip = true`, `panic = "abort"`.

## Fichiers utilisateur (XDG)
- `~/.config/addr/config.toml` : réglages globaux (`active_loadout`, `keyboard_layout` manuel, `polling_rate`, thème à venir).
- `$XDG_RUNTIME_DIR/addr-kwin-window.js` : script KWin, le temps que le démon tourne.
- `~/.config/addr/loadouts/<id>.toml` : un fichier par Loadout (export = version canonique du fichier). Accès uniquement via `addr_core::Store` (validation, écriture atomique, « Défaut » garanti).
- Format versionné : `addr_core::format` (`SCHEMA_VERSION`, tableau `MIGRATIONS` vN → vN+1 sur la table TOML brute).
