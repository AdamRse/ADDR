# Décisions

Format : `D<n> — choix — raison`. Ajouter les nouvelles en bas, ne jamais supprimer (marquer « remplacée par Dn »).

- D1 — Rust stable — performances, sûreté, erreurs du compilateur utiles pour le codage par IA.
- D2 — Espace utilisateur (hidraw/evdev/uinput), pas de module noyau — sûr, aucune recompilation lors des mises à jour du noyau.
- D3 — Mémoire interne d'abord, démon dormant `addrd` seulement pour fenêtres/macros — exigence « transparent, 0 ressource ». Précisée par D15.
- D4 — CLI d'abord, GUI Slint ensuite — tests rapides ; Slint est léger et son DSL est proche du HTML/CSS.
- D5 — Terme « Loadout » pour les profils de jeu — vocabulaire gaming, évite la confusion avec les slots matériels de la souris.
- D6 — Touches stockées en position physique (keycode), affichées via xkbcommon — fiabilité AZERTY/QWERTY/QWERTZ.
- D7 — Fenêtre active sous KDE Wayland via un script KWin → D-Bus — seule méthode fiable sous Wayland, et événementielle.
- D8 — Nom « ADDR », bins `addr`, `addrd`, `addr-gui`.
- D9 — Accès sans root via une règle udev `TAG+="uaccess"` (hidraw de la souris + `/dev/uinput`).
- D10 — Licence GPL-3.0-or-later — exigence libre et open source ; copyleft compatible avec ckb-next (GPL-2.0-or-later) et OpenRGB (GPL-2.0-or-later).
- D11 — Branche principale `master` (créée par l'humain).

- D12 — Remote `origin` = `git@github.com:AdamRse/ADDR.git` — configuré par l'humain.
- D13 — Édition Rust 2024, MSRV 1.85 (MSRV remplacée par D25), `Cargo.lock` versionné — projet de binaires, builds reproductibles.
- D14 — Lints workspace : `unsafe_code = "deny"` (dérogation locale `#[allow]` justifiée en commentaire si un ioctl l'exige), `clippy::unwrap_used`/`expect_used` en warn (bloquants via `-D warnings` ; autorisés dans les tests via `clippy.toml`, `#[allow]` explicite dans `main`), `missing_docs` en warn — applique les règles de code d'AGENTS.md automatiquement.
- D15 — Mémoire interne pour DPI, lift, angle snap et couleurs ; remaps de boutons, macros et séquences via `addrd` (grab du nœud evdev « Keyboard » + uinput) — aucune commande publique ne stocke de remap dans la souris, pas de Windows/iCUE pour en capturer (réponse de l'humain, étape 1). Le pointeur reste sur un nœud distinct et n'est jamais grab.
- D16 — `hidapi` (backend `linux-native`) ouvert par chemin, découverte désactivée (`disable_device_discovery`) ; les nœuds sont trouvés en lisant sysfs — détection instantanée, sans droits, sans énumération.
- D17 — La règle udev donne aussi `uaccess` sur les nœuds evdev de la souris — nécessaire pour lire/grab les boutons sans root. Limité à cette souris et à l'utilisateur de la session active.
- D18 — Toute lecture du protocole passe par `nxp::query` (CMD_GET uniquement) ; chaque écriture sera ajoutée individuellement après vérification dans `protocol.md` — garde-fou contre l'écriture de commandes inconnues.
- D19 — ckb-next doit être arrêté pendant l'usage d'ADDR (il met la souris en mode logiciel et lit les mêmes interfaces) — `sudo systemctl stop ckb-next-daemon` ; désactivation définitive laissée à l'humain une fois le remap d'ADDR disponible.
- D20 — Identifiant de Loadout = slug du nom (`counter-strike-2`), aussi nom du fichier, non stocké dans le fichier et inchangé au renommage ; doublons `-2`, `-3`… — lisible et facile à taper (choix de l'humain, étape 2).
- D21 — Loadout « Défaut » (`default.toml`) créé s'il manque, renommable, jamais supprimable ; il redevient actif si l'actif est supprimé — toujours un Loadout de repli (choix de l'humain).
- D22 — Noms de Loadout uniques (insensible à la casse). Import en conflit : renommé « Nom (2) », `--replace` écrase en gardant l'identifiant existant (choix de l'humain).
- D23 — `serde` + `toml` + `directories` dans `addr-core` ; table des keycodes générée depuis `linux/input-event-codes.h` et versionnée (`keycode_table.rs`) plutôt que dépendre d'`evdev` — `core` reste sans dépendance système.
- D24 — Validation stricte : `deny_unknown_fields` partout (limite serde : champ en trop ignoré sur les actions sans paramètre), séquences équilibrées (tout `press` a son `release`), fichiers ≤ 1 Mio, écritures atomiques (temporaire + renommage). Un fichier plus récent que le binaire est refusé.
- D25 — `zbus` 6 (features `tokio` + `proxy`, sans runtime interne) dès l'étape 3, `tokio` (`rt`) pour les appels D-Bus de la CLI ; MSRV relevée à 1.89 (exigée par zbus 6) — zbus 6 n'a plus d'API bloquante ; même pile que le futur démon, aucun thread supplémentaire. `futures_core` vient de `zbus::export` (pas de dépendance en plus).
- D26 — Détection du layout : réglage manuel (`keyboard_layout` dans `config.toml`) **prioritaire** (choix de l'humain), puis KDE D-Bus, `kxkbrc`, `XKB_DEFAULT_*`, `locale1`, `us`. KDE ne donne pas la variante : elle est reprise d'une autre source qui liste le même layout à la même position. Suivi à chaud : signaux KDE `layoutChanged`/`layoutListChanged`.
- D27 — Texte → touches : frappe directe d'abord (bloc principal avant pavé, puis moins de modificateurs), sinon touche morte + touche via la table Compose de la locale (choix de l'humain : « ê » = `^` puis `e`). Verr. Maj et NumLock jamais utilisés comme modificateurs.
- D28 — `Keymap` précalcule libellés et table des caractères à la compilation (xkbcommon, contexte sans `XKB_DEFAULT_*`, modèle `pc105`) : consultation sans FFI, type `Send + Sync`. Libellés en français pour les touches spéciales, nom evdev pour les touches sans caractère.
- D29 — Crate `addr-ipc` (noms D-Bus + proxy) partagée par démon, CLI et GUI — un seul contrat, sans que la CLI dépende du binaire du démon. Noms : `io.github.adamrse.Addr` / `/io/github/adamrse/Addr` / interface versionnée `io.github.adamrse.Addr1`.
- D30 — Une seule instance : nom D-Bus demandé **sans** remplacement (zbus remplace par défaut) et **avant** de toucher à la souris — une seconde instance s'arrête sans effet, deux démons ne pilotent jamais la souris.
- D31 — Hotplug : tout événement udev hidraw/`eventN` relance une lecture de sysfs ; la souris est prête quand ses nœuds utiles sont initialisés par udev (`is_initialized`, droits `uaccess` posés) ; seules les transitions comptent — robuste aux rafales et aux événements manqués, sans polling.
- D32 — `AsyncFd::register_with_interest` (tokio 1.54 a déprécié les constructeurs sûrs) : dérogation D14 locale et justifiée dans `hotplug.rs` (la socket udev possède son descripteur).
- D33 — Installation de développement utilisateur sans sudo (`scripts/install-user.sh` : `~/.local/bin`, `~/.config/systemd/user`), service activé à la connexion (`WantedBy=default.target`) — choix de l'humain, étape 4. `Type=dbus` : prêt quand le nom est pris. Le `.deb` (étape 11) utilisera `@BINDIR@=/usr/bin`.
- D34 — Logs : `log` + `env_logger` sans features par défaut (pas de regex ni de couleurs), sans horodatage (journald horodate).
- D35 — La vérification du firmware à l'attache est non bloquante : juste après un branchement, la souris met ~0,5 s à répondre (timeout 1 s).
- D36 — Budget mémoire : 4,8 Mo de RSS en release (dont 2,5 Mo de bibliothèques partagées), marge faible. Si l'étape 5 dépasse 5 Mo : `opt-level = "s"` pour `addr-daemon` (profil par paquet), puis réduire les features. Appliqué par D37.
- D37 — Profil release en `opt-level = "s"` pour tout le workspace — l'étape 5 portait `addrd` à 5,08 Mo ; `"s"` sur le seul paquet du démon **grossit** le binaire (LTO avec des dépendances en `3`), sur tout l'arbre il passe de 1,95 à 1,59 Mo et le RSS à 4,7 Mo. La GUI (étape 8) pourra repasser en `3` par paquet si besoin.
- D38 — Remap à deux modes, choisis par Loadout (choix de l'humain : latéraux + DPI± + clic molette) : **matériel** si seuls des latéraux sont remappés (grab du nœud « Keyboard », aucune écriture, 0 % CPU même souris en mouvement) ; **logiciel** (`07 04 02` + routage) si DPI± ou le clic molette le sont (lecture du rapport Corsair sur hidraw0, ~1 % d'un cœur souris en mouvement, 0 au repos). Clic molette routé vers ADDR seulement s'il est remappé. Molette haut/bas non remappables (pointeur jamais grab, D15) : la CLI les refuse.
- D39 — Sécurité du mode logiciel : clics gauche/droit forcés en HID dans `set_button_routing` ; retour au mode matériel (palier DPI restauré) au détachement, à l'arrêt et à chaque attache (un démon tué en mode logiciel est réparé au redémarrage, `Restart=on-failure`). Pire cas (SIGKILL) : latéraux et DPI inertes jusqu'au redémarrage ou au rebranchement, pointeur intact.
- D40 — Actions DPI par **valeurs actives** uniquement (aucune usure) ; palier relu à chaque action. `dpi_shift` sans valeur = palier sniper ; avec valeur = valeur active du palier courant remplacée puis restaurée (le firmware ignore l'écriture de la valeur du sniper). `dpi up/down` bornés, `dpi cycle` boucle.
- D41 — Comportement d'origine rejoué en mode logiciel tel qu'observé : DPI avant (`dpi_up`) = premier palier, DPI arrière (`dpi_down`) = palier suivant en boucle — c'est ce que fait la souris de l'humain (cf. `protocol.md`).
- D42 — Deux périphériques uinput (« ADDR virtual keyboard » / « … mouse ») créés au premier Loadout qui remappe, détruits au détachement — libinput classe chacun sans ambiguïté ; aucun périphérique virtuel avec « Défaut » vide.
- D43 — Séquences : une tâche tokio par séquence, annulable (relâchement des entrées tenues à la destruction) ; tour de boucle d'au moins 10 ms pour `while_held`/`toggle`/`times` (pas de saturation) ; `tap` sans délai interne ; un changement de Loadout relâche tout. Bindings préparés au chargement : aucun calcul ni allocation à l'appui (sauf lancement de séquence).
- D44 — CLI `addr bind` : caractère seul traduit selon le layout actif (« a » → `KEY_Q` en AZERTY, « A » ajoute Shift), noms `KEY_*`/`f5` = positions physiques (choix de l'humain : les deux) ; `text` converti à l'enregistrement (le Loadout ne stocke que des keycodes) ; pas `KIND:ENTRÉE[:DÉLAI]`.
- D45 — Dépendance `libc` (déjà dans l'arbre via `evdev`/`hidapi`) pour `O_NONBLOCK` ; lecteur hidraw asynchrone par `AsyncFd::register_with_interest`, même dérogation que D32.

## À confirmer avec l'humain (le premier agent concerné pose la question)
- (aucune)
