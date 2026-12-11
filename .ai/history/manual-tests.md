# Tests manuels des étapes 0 à 11 (archive)

> Historique extrait du README. Utile comme base pour un script de protocole (non-régression). Les nouveaux tests manuels passent par un script, voir `AGENTS.md`.

### Étape 0 — Fondations
1. `cargo build --release` se termine sans erreur.
2. `./target/release/addr` affiche `addr 0.1.0`.

### Étape 1 — Protocole et détection
1. `sudo systemctl stop ckb-next-daemon` puis `sudo scripts/install.sh` (une fois).
2. `cargo build --release && ./target/release/addr probe` : affiche la souris, ses interfaces, « Firmware : 3.20 », le polling, les paliers DPI et les couleurs, **sans sudo**.
3. `./target/release/addr probe --events 30` : appuyer sur les boutons. Les latéraux affichent `KEY_1` à `KEY_EQUAL`, les clics `BTN_*`, la molette `REL_WHEEL`. Les boutons DPI n'affichent rien (c'est normal). Le pointeur reste utilisable.
4. `cargo test --workspace -- --ignored` (souris branchée) : 2 tests matériels OK.

### Étape 2 — Modèle Loadout
Sans souris. Pour ne pas toucher à votre configuration, travaillez dans un dossier de test :
```sh
cargo build --release && export XDG_CONFIG_HOME=/tmp/addr-test && A=./target/release/addr
```
1. `$A loadout list` : affiche `* default  Défaut`.
2. `$A loadout new "Counter-Strike 2"` puis `$A loadout use counter-strike-2` : `list` met l'étoile sur `counter-strike-2`.
3. Ajouter à la fin de `/tmp/addr-test/addr/loadouts/counter-strike-2.toml` :
   ```toml
   [bindings.side_1]
   label = "Grenade"
   action = { type = "key", key = "KEY_G", modifiers = ["ctrl"] }
   ```
   `$A loadout show` affiche `side_1  Grenade  touche Ctrl+KEY_G  [KEY_G=G]`.
4. `$A loadout export counter-strike-2 /tmp/cs2.toml` puis `$A loadout import /tmp/cs2.toml` : importé sous « Counter-Strike 2 (2) ».
5. Remplacer `side_1` par `left` dans `/tmp/cs2.toml` : `$A loadout import /tmp/cs2.toml` est refusé (clic gauche protégé) et rien n'est créé.
6. `$A loadout rm default` est refusé ; `$A loadout rm counter-strike-2` fonctionne et « Défaut » redevient actif.
7. Nettoyage : `rm -r /tmp/addr-test /tmp/cs2.toml && unset XDG_CONFIG_HOME`.

### Étape 3 — Layouts clavier
Sans souris. Même dossier de test que l'étape 2 :
```sh
cargo build --release && export XDG_CONFIG_HOME=/tmp/addr-test && A=./target/release/addr
```
1. `$A layout` : affiche votre layout (`fr — source : KDE Plasma`) et `KEY_Q → A, KEY_W → Z`.
2. `$A layout label KEY_Q KEY_Y --layout de` : `Q` et `Z` (QWERTZ).
3. `$A layout type "Été ê @"` : `ê` = `KEY_LEFTBRACE [^] puis KEY_E`, `@` = `AltGr+KEY_0`. `$A layout type "ç" --layout us` échoue avec un message clair.
4. Suivi à chaud : si vous avez au moins deux layouts dans KDE (Configuration du système → Clavier → Dispositions), lancez `$A layout watch` puis changez de layout (raccourci ou applet) : chaque changement s'affiche. Ctrl+C pour quitter.
5. `$A layout set de` puis `$A layout` : source « réglage manuel ». `$A layout set zz` est refusé. `$A layout set --auto` revient à KDE.
6. `cargo test --workspace -- --ignored detects_session --nocapture` : affiche le layout détecté.
7. Nettoyage : `rm -r /tmp/addr-test && unset XDG_CONFIG_HOME`.

### Étape 4 — Démon `addrd`
Souris branchée, ckb-next arrêté, règle udev installée (étape 1).
1. `scripts/install-user.sh` (sans sudo) se termine par « Démon actif ». `systemctl --user status addrd` affiche `active (running)` et `Tasks: 1`.
2. `journalctl --user -u addrd -n 10` montre « souris branchée », « souris prête (…, firmware 3.20) » et « Loadout « Défaut » … appliqué ».
3. `addr daemon status --sample 30` (sans toucher la souris) : `Mémoire (RSS)` < 5 Mo, `Threads : 1`, `CPU au repos : 0.00 %`.
4. Branchement à chaud : lancez `journalctl --user -u addrd -f`, débranchez la souris (« souris débranchée », « souris libérée »), attendez 3 s, rebranchez-la (« souris branchée », puis le Loadout appliqué). Un seul message par branchement. Ctrl+C pour quitter.
5. `addr loadout new "Test"` puis `addr loadout use test` : le journal affiche aussitôt « Loadout « Test » (test) appliqué ». `addr loadout use nope` est refusé. `addr loadout use default && addr loadout rm test`.
6. Une seule instance : `addrd` lancé à la main répond « un autre addrd tourne déjà » et s'arrête.
7. `systemctl --user stop addrd` : le journal affiche « souris libérée » puis « arrêt ». `addr daemon status` répond « addrd ne tourne pas ». `systemctl --user start addrd` pour le relancer.
8. Redémarrage de session (facultatif) : après reconnexion, `systemctl --user status addrd` est `active` sans action de votre part.

### Étape 5 — Remap des boutons
Souris branchée, ckb-next arrêté, `scripts/install-user.sh` relancé. Ouvrez un document vide dans Kate pour voir les frappes.
1. Loadout de test :
   ```sh
   addr loadout new "Test" && addr loadout use test
   addr bind side_1 key a && addr bind side_2 text "Été ê" && addr bind side_3 seq tap:z:150 --mode while_held
   addr bind side_4 dpi shift 400 && addr bind side_5 mouse back && addr bind side_6 disabled
   ```
   `journalctl --user -u addrd -n 5` affiche « boutons latéraux capturés » puis « 6 bouton(s) remappé(s) ».
2. Latéral 1 tape « a » (aussi en AZERTY) ; 2 tape « Été ê » ; 3 maintenu tape « z » en boucle et s'arrête au relâchement ; 4 maintenu ralentit le pointeur (400 DPI) jusqu'au relâchement ; 5 = page précédente dans un navigateur ; 6 ne fait rien ; 7 à 12 gardent leur comportement d'origine (« è_çà)= » en AZERTY). Clics et molette normaux, aucune latence perceptible.
3. Mode logiciel : `addr bind wheel_click text "molette" && addr bind dpi_down dpi shift` ; le journal affiche « mode logiciel activé ». Clic molette tape « molette » ; DPI arrière maintenu = sniper ; DPI avant (sans binding) ramène au premier palier comme d'origine ; les latéraux du point 2 fonctionnent toujours.
4. `addr loadout use default` : le journal affiche « mode matériel rétabli » et « boutons latéraux relâchés » ; tous les boutons retrouvent leur comportement d'origine, le palier DPI est conservé.
5. `addr loadout use test`, puis `systemctl --user stop addrd` : souris redevenue normale. `systemctl --user start addrd`.
6. Débranchez la souris en mode logiciel, rebranchez-la : le Loadout est réappliqué, le journal ne montre aucune erreur.
7. `addr bind wheel_up mouse back` est refusé ; `addr bind left disabled` est refusé.
8. `addr daemon status --sample 30` sans toucher la souris : RSS < 5 Mo, 1 thread, 0.00 %.
9. `cargo test --workspace -- --ignored` (souris branchée, démon arrêté) : tests matériels OK (dont 2 qui écrivent puis restaurent le DPI actif).
10. Nettoyage : `addr loadout use default && addr loadout rm test`.

### Étape 6 — DPI et polling rate
Souris branchée, ckb-next arrêté, `scripts/install-user.sh` relancé.
1. `addr dpi` : affiche « DPI : réglages de la souris » puis les paliers actuels de la souris (le courant est marqué).
2. Loadout de test :
   ```sh
   addr loadout new "Test" && addr loadout use test
   addr dpi stages 400:#ff0000 1600:#00ff00 3200:#0000ff && addr dpi start 2
   ```
   L'indicateur DPI passe au vert, le pointeur est à 1600 DPI. `addr dpi` montre les paliers 4 et 5 « désactivé ».
3. Bouton DPI arrière (sans binding) : palier suivant en boucle (vert → bleu → rouge → vert…), sans jamais passer par les paliers 4 et 5 ; DPI avant ramène au premier palier (rouge).
4. `addr dpi lift 1 && addr dpi snap on` : `addr dpi` affiche « lift 1 · angle snap oui ». Soulevez légèrement la souris : le pointeur s'arrête dès qu'elle quitte le tapis ; un trait à main levée dans un logiciel de dessin est plus droit.
5. Sniper du Loadout : `addr dpi sniper 200 && addr bind side_1 dpi shift`. Latéral 1 maintenu = pointeur très lent ; relâché = retour au palier d'avant.
6. `addr loadout use default` : l'indicateur et les DPI redeviennent ceux d'origine (`addr dpi` affiche les valeurs du point 1). `addr loadout use test` : réglages du Loadout de retour.
7. Avec le Loadout « Test » actif, `systemctl --user stop addrd` : la souris reprend ses réglages d'origine. `systemctl --user start addrd` : ceux du Loadout reviennent. Débranchez/rebranchez : idem.
8. Polling : `addr polling set 500` (pointeur figé ~1 s), puis `addr polling` affiche « Souris : 500 Hz ». Débranchez/rebranchez la souris : toujours 500 Hz (la souris l'enregistre : il tient aussi après un redémarrage du PC). `addr polling set 1000` pour revenir.
9. `addr dpi stages 125` et `addr dpi lift 9` sont refusés avec un message clair.
10. `addr daemon status --sample 30` sans toucher la souris : RSS < 5 Mo, 1 thread, 0.00 %.
11. `cargo test --workspace -- --ignored` (souris branchée) : 5 tests matériels OK (ils écrivent puis restaurent des valeurs actives).
12. Nettoyage : `addr loadout use default && addr loadout rm test`.

### Étape 7 — Détection de fenêtre
KDE Plasma, souris branchée, `scripts/install-user.sh` relancé.
1. `journalctl --user -u addrd -n 10` affiche « détection de fenêtre : kwin ». `addr daemon status` affiche « Fenêtres : kwin, fenêtre active … ».
2. `addr window` affiche la classe de votre terminal (ex. `org.kde.konsole`) et « Règle : aucune ».
3. Loadout de test lié à Kate :
   ```sh
   addr loadout new "Test" && addr bind side_1 key a --loadout test
   addr window add --next --loadout test      # puis cliquez sur une fenêtre Kate
   ```
   La règle ajoutée est `org.kde.kate`.
4. `journalctl --user -u addrd -f` dans le terminal, puis cliquez sur Kate : « Loadout test (fenêtre org.kde.kate) », et le latéral 1 tape « a ». Revenez au terminal : « Défaut » est réappliqué, le latéral 1 tape de nouveau « 1 » (ou « & » en AZERTY). Faites plusieurs allers-retours : un seul message à chaque fois, sans délai perceptible.
5. `addr window watch`, puis passez d'une fenêtre à l'autre (Alt+Tab, bureau vide, menu des applications) : chaque fenêtre s'affiche avec son Loadout. Le bureau vide affiche `(bureau)` ; ouvrir le menu ou cliquer sur le panneau ne change rien. Ctrl+C.
6. Choix temporaire : `addr bind side_2 loadout next --loadout test`. Dans Kate, le latéral 2 passe au Loadout suivant. Revenez au terminal puis à Kate : le Loadout « Test » revient. `addr loadout list` garde l'étoile sur « Défaut ».
7. Règle « contient » : `addr window rm org.kde.kate --loadout test && addr window add KATE --contains --loadout test` : Kate active toujours « Test ». Avec `--case-sensitive` en plus (`rm` puis `add`), elle ne le fait plus.
8. `systemctl --user stop addrd` : `qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.isScriptLoaded addr-window` répond `false`. `systemctl --user start addrd` : `true`.
9. `addr daemon status --sample 30` sans toucher à rien : RSS < 5 Mo, 1 thread, 0.00 %.
10. Nettoyage : `addr loadout rm test`.

### Étape 8 — Socle de l'interface graphique
KDE Plasma, souris branchée, `scripts/install-user.sh` relancé.
1. Ouvrez le menu des applications et cherchez « ADDR » : l'entrée a son icône (souris bleue). Lancez-la : la fenêtre s'ouvre presque instantanément, et la barre des tâches affiche la même icône.
2. Barre du haut : « Souris branchée », « Démon actif », « Fenêtre : io.github.adamrse.Addr » (la fenêtre d'ADDR elle-même), « Loadout actif : Défaut ». En bas à gauche : « Démon 0.1.0 ».
3. Cliquez sur Loadouts, Boutons et RGB dans la barre latérale : chaque page s'affiche et l'entrée choisie est surlignée.
4. Changement de Loadout dans les deux sens :
   ```sh
   addr loadout new "Test"
   addr loadout use test       # la liste du haut affiche « Test » tout de suite
   ```
   Puis choisissez « Défaut » dans la liste du haut : `addr loadout list` met l'étoile sur « Défaut ».
5. Cliquez sur un terminal, puis revenez sur ADDR : la classe de fenêtre change (ex. `org.kde.konsole`).
6. `systemctl --user stop addrd` : un bandeau orange « Le démon addrd est arrêté… » apparaît, la souris passe à « état inconnu ». Changez de Loadout dans la liste : ça marche (fichiers modifiés directement, `addr loadout list` le confirme). Cliquez sur **Démarrer le démon** : le bouton affiche « Démarrage… », puis le bandeau disparaît et « Démon actif » revient.
7. Anglais et thème clair : ajoutez à `~/.config/addr/config.toml` les lignes `language = "en"`, puis `[theme]` et `base = "light"`, et relancez ADDR : textes en anglais, thème clair. Ajoutez `accent = "#e05a2f"` : l'accent devient orange. Ajoutez `oops = 1` puis lancez `addr-gui` dans un terminal : un avertissement « [theme] oops ignoré : clé inconnue » s'affiche, et le reste s'applique. Retirez ces lignes ensuite.
8. Au repos, fenêtre ouverte : `top -p $(pidof addr-gui)` affiche 0 % CPU ; `RUST_LOG=addr_gui=debug addr-gui` affiche « fenêtre prête en … ms » (moins de 300).
9. Fermez la fenêtre : `pidof addr-gui` ne renvoie plus rien, et le démon tourne toujours.
10. Nettoyage : `addr loadout use default && addr loadout rm test`.

### Étape 9 — Pages Loadouts et Boutons
KDE Plasma, souris branchée, démon actif, `scripts/install-user.sh` relancé. Ces tests modifient vos Loadouts : sauvegardez d'abord `cp -r ~/.config/addr ~/addr-sauvegarde`.
1. **Loadouts** → **Nouveau**, nom « Test GUI », **Valider** : il apparaît dans la liste et s'ouvre. `addr loadout list` le montre.
2. **Renommer** en « Test 2 », **Dupliquer** (« Test 2 (copie) » proposé), puis supprimez la copie (**Supprimer** → confirmer). « Défaut » : le bouton **Supprimer** est grisé.
3. Dans un terminal : `addr loadout rename test-gui "Renommé CLI"` : le nom change aussitôt dans la fenêtre, sans la relancer.
4. Règles : tapez `konsole`, **Ajouter** ; cochez **Contient** ; modifiez le texte et validez par Entrée ; supprimez la règle (corbeille). Puis **Capturer la prochaine fenêtre**, cliquez sur un terminal : bandeau vert « Règle ajoutée pour la fenêtre « org.kde.konsole » », la règle est dans la liste. Revenez sur ADDR, cliquez sur le terminal : la barre du haut affiche ce Loadout actif ; revenez : le Loadout de base revient. Supprimez la règle.
5. **Exporter…** : la fenêtre de fichiers de Plasma s'ouvre avec `test-gui.toml` proposé ; enregistrez dans `~/Documents`. **Importer…** ce fichier : bandeau « importé sous le nom « … (2) » ». Supprimez l'import.
6. **Boutons**, Loadout modifié « Renommé CLI » : le schéma s'affiche ; clics gauche/droit et crans de molette sont grisés (survol : « non remappable »). **Vérifiez l'orientation du panneau latéral** : le bouton 1 du schéma (en haut à gauche, côté « avant ») doit correspondre au bouton physique qui donne `KEY_1` avec un Loadout sans binding actif (`addr probe --events 30`). Sinon, signalez la vraie disposition.
7. Cliquez **Latéral 1** → Action « Touche clavier » → cliquez le champ → appuyez sur `A` (clavier AZERTY) : il affiche « A » ; **Clavier visuel** : la touche « A » est surlignée (position `KEY_Q`). Cochez Ctrl, Label « Test », **Enregistrer**. Le schéma affiche « Test » ; `addr loadout show test-gui` (l'identifiant ne change pas au renommage) montre `KEY_Q` avec `ctrl`. Rendez ce Loadout actif et appuyez sur le latéral 1 dans un éditeur de texte : Ctrl+A (tout sélectionner).
8. Capture des modificateurs : sur **Latéral 2**, cliquez le champ, appuyez seulement sur Maj puis relâchez : « Maj gauche ». Puis Ctrl+Shift+E : « E » avec Ctrl et Shift cochés.
9. Séquence : **Latéral 3** → « Séquence (macro) », mode « Une fois par appui », texte `gg` délai 20 → **Ajouter le texte** : deux pas « Taper G ». **Ajouter un pas**, choisissez « clic gauche » comme entrée ; montez-le avec ↑ ; **Enregistrer**. Testez dans un éditeur. Puis ajoutez un pas « Appuyer » sans « Relâcher » et enregistrez : message « Binding refusé : … reste enfoncée à la fin ».
10. **DPI arrière** → « DPI : sniper », cochez **DPI précis**, `400`, **Enregistrer** : maintenir le bouton ralentit le pointeur.
11. **Fermez** l'éditeur sans enregistrer après une modification : rien n'est écrit (`addr loadout show`).
12. Changez de layout clavier dans Plasma (si vous en avez plusieurs) : le clavier visuel et les libellés suivent.
13. Au repos, fenêtre ouverte : `top -p $(pidof addr-gui)` affiche 0 % CPU.
14. Nettoyage : `addr loadout use default`, supprimez « Renommé CLI » dans la page Loadouts, puis comparez avec la sauvegarde.

### Étape 10 — RGB
Souris branchée, `scripts/install-user.sh` relancé (le démon doit être la nouvelle version : `systemctl --user status addrd` le montre redémarré). Regardez la souris pendant ces tests.
1. `addr loadout new "Test RGB" && addr loadout use test-rgb` : l'éclairage ne change pas (Loadout sans couleurs).
2. Identification des zones :
   ```sh
   addr rgb set front '#ff0000' && addr rgb set wheel '#00ff00' && addr rgb set side '#0000ff' && addr rgb set logo '#ffffff'
   ```
   Attendu : bande avant **rouge**, molette **verte**, bloc latéral **bleu**, logo **blanc**, et l'animation s'arrête. **Signalez toute zone inversée.** `addr rgb` affiche ces quatre couleurs comme « couleurs affichées ».
3. Indicateur DPI non réglé : changez de palier avec les boutons DPI. **L'indicateur suit-il la couleur du palier ?** (hypothèse à confirmer)
4. `addr rgb set dpi '#ff00ff'` : l'indicateur devient magenta, même en changeant de palier ? Puis `addr rgb unset dpi` : il reprend la couleur du palier.
5. `addr rgb set side off` : le bloc latéral s'éteint. `addr rgb set all '#ff6000'` : tout passe à l'orange sauf l'indicateur DPI.
6. `addr loadout use default` : l'éclairage animé de la souris revient. `addr loadout use test-rgb` : l'orange revient.
7. `systemctl --user stop addrd` : l'éclairage animé revient. `systemctl --user start addrd` : l'orange revient.
8. Interface : ouvrez **RGB**, Loadout modifié « Test RGB ». Cliquez une zone (aperçu ou ligne), puis une couleur de la palette : la souris change aussitôt. Tapez `#00ffff` dans le champ du logo : il change dès le dernier caractère ; `#00ff` puis Entrée : le champ s'encadre de rouge et rien ne change. **Éclairage de la souris** : l'animation revient et les lignes disparaissent ; **Couleurs fixes** : tout passe au blanc.
9. Au repos : `top -p $(pidof addrd)` affiche 0 % CPU avec des couleurs fixes.
10. Nettoyage : `addr loadout use default && addr loadout rm test-rgb`.

### Étape 11 — Paquet
Souris branchée, KDE Plasma. Ces tests remplacent l'installation de développement par le paquet (vos Loadouts sont conservés).
1. Retirez l'installation de développement : `scripts/uninstall-user.sh` puis `sudo scripts/uninstall.sh`. `which addr` ne renvoie plus rien.
2. `scripts/build-deb.sh` : se termine par « Paquet : …/target/deb/addr_0.1.0_amd64.deb ». `scripts/test-deb.sh` (Docker) : toutes les lignes `ok`, puis « Paquet vérifié ».
3. `sudo apt install ./target/deb/addr_0.1.0_amd64.deb` : aucune erreur (avertissement ckb-next seulement s'il tourne). Sans vous reconnecter, `systemctl --user status addrd` affiche `active (running)`, `/usr/lib/systemd/user/addrd.service; enabled` et `/usr/bin/addrd`. Votre Loadout de base est appliqué à la souris.
4. `which addr` affiche `/usr/bin/addr` ; `ls -l /dev/hidraw*` montre un `+` sur les nœuds de la souris ; `addr probe` fonctionne sans sudo.
5. Menu des applications : **ADDR** avec son icône lance l'interface (« Démon actif », « Souris branchée »). Facultatif : Discover affiche la fiche d'ADDR (description, licence).
6. Mise à jour : `sudo apt install --reinstall ./target/deb/addr_0.1.0_amd64.deb` ; `systemctl --user status addrd` montre un démarrage de quelques secondes (démon relancé).
7. `systemctl --user mask --now addrd` : démon arrêté, la souris retrouve ses réglages. `systemctl --user unmask addrd && systemctl --user start addrd` : il revient.
8. Redémarrez la session : le démon est actif sans action de votre part.
9. `sudo apt remove addr` : la souris retrouve son éclairage et ses réglages, `which addr` ne renvoie rien, ADDR disparaît du menu, `~/.config/addr` est intact. Puis réinstallez le paquet (point 3) pour l'usage quotidien, ou revenez à l'installation de développement (`sudo scripts/install.sh` puis `scripts/install-user.sh`).
10. Paquet installé, `scripts/install-user.sh` refuse de s'installer et explique pourquoi.
