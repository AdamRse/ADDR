# Protocole HID — Scimitar RGB Elite

Vérifié sur la souris de l'humain : USB `1b1c:1b8b`, firmware 3.20, bootloader 3.06, USB full speed (12 Mb/s).
Ce qui n'est pas vérifié est marqué `[hypothèse]`. Code : `crates/addr-device/src/{sysfs,descriptor,nxp,hid}.rs`.

## Sources de référence (lire, ne pas copier le code)
- ckb-next `src/daemon/` : `nxp_proto.h` (constantes), `dpi.c`, `led_mouse.c`, `profile_mouse.c`, `device_mouse.c`, `firmware.c`. Le 1b8b utilise le protocole **NXP** (le 1be3, révision plus récente, utilise Bragi : à ne pas confondre).
- OpenRGB `Controllers/CorsairPeripheralController/` (ouvre l'interface 1, page 0xFFC2).
- Secours : `usbmon` + Wireshark. Pas de Windows/iCUE disponible (cf. D15).

## Interfaces (`hid-generic`, aucune modification noyau)
| Interface | Nœud | Rapports (id : direction, taille, page/usage) | Rôle |
|---|---|---|---|
| 0 | hidraw0 | `0x01` entrée 9 o (souris : 32 boutons, X/Y 16 bits, molette) · `0x02` entrée 4 o (Consumer) · `0x03` entrée 63 o (0xFFC1) · `0x0E` entrée 63 o (0xFFC2) · `0x10` entrée 20 o (clavier NKRO) | Entrées + **réponses aux commandes** |
| 1 | hidraw1 | sans id : feature/entrée/sortie 64 o (0xFFC2 usage 4) | **Envoi des commandes** |

Nœuds evdev créés par le noyau (interface 0) : pointeur (« … Gaming Mouse »), « Consumer Control », 2 nœuds sans touches, « Keyboard ». Leur numéro `eventN` change à chaque branchement : toujours les retrouver via sysfs (`<hid>/input/inputM/eventN`).

## Transport
- Requête : écrire 65 octets sur **hidraw1** = `00` (pas d'id de rapport) + paquet de 64 octets.
- Réponse : arrive sur **hidraw0** comme rapport d'entrée `0x0E` (64 octets id compris), mêlée aux rapports souris. Rien n'arrive sur hidraw1.
- Correspondance : la réponse répète les 4 premiers octets de la requête (`IDENT` : seulement les 2 premiers). Délai observé < 10 ms (≈ 0,5 s juste après un branchement, le temps que la souris démarre), timeout ADDR 1 s.
- Purger les paquets en attente sur hidraw0 avant une série de requêtes.
- Ouvrir hidraw1 coûte ~50 ms (hidraw0 ~0 ms) : le démon garde le canal ouvert tant que la souris est attachée, et le purge avant chaque réutilisation (D80).

## Commandes (octet 0 = `0x0E` lecture, `0x07` écriture)
Octet 3 des sous-commandes `0x13` : `00` = valeur active, `01` = mémoire interne.

| But | Requête (hex) | Réponse | Vérifié |
|---|---|---|---|
| Identification | `0e 01` | [8..10] firmware BCD LE (`20 03` = 3.20), [10..12] bootloader, [12..14] VID LE, [14..16] PID LE, [16] intervalle de polling en ms, [20] type (`c1`) | oui |
| Masque des paliers DPI | `0e 13 05 MM` | [4] bit n = palier n actif (`3f`) | oui |
| Palier DPI courant | `0e 13 02 MM` | [4] 0–5 | oui |
| Lift-off | `0e 13 03 MM` | [4] valeur brute (actif 5, mémoire 3) | oui (sens des valeurs : `[hypothèse]` 1 bas → 5 haut) |
| Angle snap | `0e 13 04 MM` | [4] 0/1 | oui |
| Palier DPI n (0 = sniper) | `0e 13 dN MM` | [5..7] X LE, [7..9] Y LE, [9..12] couleur RGB de l'indicateur | oui en actif. En mémoire, paliers 1–5 : X=0, Y=0xBCBC (non interprété, valeurs non initialisées ?) ; couleurs cohérentes |
| Couleur zone n | `0e 13 1N MM` (N = 0–3 : avant, logo, molette, côté) | [4..7] RGB. Actif = couleur affichée (change sans cesse pendant un effet animé) | oui |
| GUID du profil stocké | `0e 15 01 0E` (E = 0 profil, 1 mode) | [4..20] | lecture oui (vide ici) |
| Nom du profil stocké | `0e 16 01 0E` | [4..64] UTF-16LE terminé par 0 (« Adam » / « Default ») | oui |

## Écritures (`07`) — aucune réponse
Seules celles-ci existent dans ADDR (`nxp::set_*`, `nxp::save_colors`, D18). Une seule écrit en mémoire interne : les couleurs enregistrées. Vérifiées sur la souris (`tests/hardware.rs` : écrit, relit, restaure, mémoire inchangée).

| But | Paquet (hex) | Constat |
|---|---|---|
| Palier DPI courant (actif) | `07 13 02 00 n` | OK, relu aussitôt |
| Valeur d'un palier (actif) | `07 13 dN 00 F XL XH YL YH R G B` (F = 1 si X ≠ Y) | OK pour les paliers 1–5, courant ou non. **Ignorée pour le sniper (N = 0)**, en mode matériel comme logiciel |
| Masque des paliers (actif) | `07 13 05 00 MM` | OK, relu aussitôt. Un palier hors masque reste sélectionnable par `07 13 02` |
| Lift (actif) | `07 13 03 00 v` (1–5) | OK |
| Angle snap (actif) | `07 13 04 00 v 05` (octet `05` repris de ckb-next) | OK |
| Mode des boutons | `07 04 MM` (01 matériel, 02 logiciel) | OK. Volatile. `02` garde tous les réglages actifs ; **`01` remet tous les réglages actifs (palier courant, valeurs et couleurs des paliers, masque, lift, snap) à ceux de la souris, même s'il y était déjà** |
| Polling rate | `07 0a 00 00 ms` (1, 2, 4, 8) | OK. **La souris se déconnecte et se reconnecte** (~1 s, nouveau numéro USB) ; la valeur tient après la reconnexion (`IDENT` [16]). Stocké dans la souris : la valeur tient après un redémarrage du PC sans démon (confirmé par l'humain, étape 7). |
| Mode d'éclairage | `07 05 MM` (02 ADDR, 01 profil) | Volatile. **`02` éteint toutes les LED** (vu par l'humain ; la relecture `0e 13 1N 00` donne pourtant les couleurs écrites) et `07 22` ne les rallume pas ; `01` ne les rallume pas non plus : seul `07 04 01` rend l'éclairage. **Ne pas utiliser** (D76) |
| Couleurs (actives) | `07 22 n 01` + n × `(zone, R, G, B)` ; zones 1 avant, 2 logo, 3 indicateur DPI, 4 molette, 5 côté | OK, vu par l'humain **en mode logiciel des boutons** (`07 04 02`, méthode de ckb-next) : toutes les zones s'affichent. En mode matériel, un effet animé écrase aussitôt les zones qu'il anime ; une zone fixe du profil prend la couleur jusqu'au prochain `07 04 01`. Mémoire inchangée |
| Couleurs enregistrées (mémoire) | `07 13 1N 01 R G B` (N = 0–3 : avant, logo, molette, côté ; 10 ms entre paquets) | Source : ckb-next `savergb_mouse` (`cmd_hwsave_mouse`). OK : relu aussitôt par `0e 13 1N 01`, couleurs affichées inchangées (`tests/hardware.rs` écrit, relit, restaure). Démon arrêté (et après rebranchement), vu par l'humain : seules les zones fixes du profil iCUE prennent la couleur enregistrée (côté) ; les zones animées (avant, molette, logo) gardent l'arc-en-ciel, stocké ailleurs (aucune commande connue pour le retirer). L'indicateur DPI n'a pas de couleur enregistrée propre (couleurs des paliers) |
| Routage des boutons (logiciel) | `07 40 14 00` + 20 × `(index 1–20, route)` ; route `80` HID, `40` Corsair | OK. Index = bit du rapport Corsair + 1 |

Non utilisées : `07 13 xx 01` (mémoire : format des paliers incohérent à la lecture, X = 0 / Y = `0xBCBC`, alors que les valeurs actives d'origine sont correctes — les réglages d'origine viennent d'ailleurs), `07 13 1N 00` (sans effet visible : l'effet du profil l'écrase).
**Interdits** : `07 02` (reset), `07 0c`/`07 0d` (firmware).

## Mode logiciel (`07 04 02`)
- Le firmware ne traite plus DPI± : ils arrivent, avec les 12 latéraux, dans le **rapport Corsair `0x03`** de hidraw0 (64 o). Les latéraux n'émettent plus `KEY_*`.
- Rapport `0x03` : octets 1–3 = bitmap little-endian, bit n = index de routage n+1 (ordre ckb-next) : 0 gauche, 1 droit, 2 molette, 3 précédent, 4 suivant, 5 **DPI avant** (`dpi_up`), 6 **DPI arrière** (`dpi_down`), 7 sniper (absent ici), 8–19 latéraux 1–12. Relevés : DPI avant `20`, DPI arrière `40`, latéral 1 `00 01`, molette `04`.
- Routage par défaut observé : clics, molette, précédent/suivant en HID, le reste en Corsair. Molette routée `40` : plus de `BTN_MIDDLE`, bit 2 du rapport `0x03`.
- Tout router en HID est inutilisable : DPI avant/arrière et latéraux deviennent `BTN_FORWARD`, `BTN_BACK`, `BTN_8`… **sur le pointeur** (non capturable, D15).
- **L'effet animé du profil est figé** tant que la souris est en mode logiciel (relu : couleurs constantes) ; `07 04 01` le relance.
- hidraw0 reçoit aussi chaque rapport de mouvement (`0x01`, 1000/s) : le lire coûte ~1 % d'un cœur souris en mouvement (0 au repos).

## Éclairage
- 5 zones (ordre ckb-next, confirmé par relecture) : avant, logo, indicateur DPI, molette, côté. L'indicateur DPI n'est pas lisible ; il suit la couleur du palier courant `[hypothèse]` tant que `07 22` ne l'écrit pas.
- Profil « Adam » (iCUE) : arc-en-ciel animé sur avant/logo/molette, côté rouge fixe. Les couleurs stockées `0e 13 1N 01` (`#e01b24`) ne sont **pas** celles affichées : l'effet vient d'une partie du profil non lue. Aucune commande connue pour écrire un effet animé.
- Prendre la main : `07 05 02` puis `07 22`. Rendre l'éclairage du profil : `07 04 01` (qui remet aussi les DPI actifs, cf. mode des boutons). `07 04 02` garde l'éclairage tel quel.
- Impossible de garder l'effet du profil sur certaines zones et de fixer les autres (D62).

## Boutons DPI en mode matériel (firmware 3.20, profil enregistré « Adam »)
Observé en traçant le palier courant : **arrière** = palier suivant, 5 → 1 (boucle), un appui maintenu ne compte qu'une fois ; **avant** = retour au palier 1 (5 → 1, 3 → 1, 1 → 1). `[hypothèse]` comportement défini par le profil enregistré (iCUE) plutôt que par le firmware. ADDR le reproduit en mode logiciel pour les boutons DPI sans binding.

## Boutons (mode matériel, par défaut)
Vérifié par `addr probe --events`, sans ckb-next.

| Bouton | Nœud evdev | Code |
|---|---|---|
| Clic gauche / droit / molette | pointeur | `BTN_LEFT` / `BTN_RIGHT` / `BTN_MIDDLE` |
| Molette haut / bas | pointeur | `REL_WHEEL` +1 / −1 |
| Latéraux 1 à 12 | « Keyboard » (séparé du pointeur) | `KEY_1`…`KEY_0`, `KEY_MINUS`, `KEY_EQUAL` |
| DPI avant / arrière | aucun | traité par le firmware (voir plus haut) |

## Capacités de la mémoire interne
- 1 profil (nom + GUID) avec 1 mode. Contenu : 6 paliers DPI (X/Y + couleur de l'indicateur), masque, palier courant, lift, angle snap, couleur de 4 zones.
- **Aucune commande publique pour stocker des remaps de boutons ou des macros.** Les remaps passent donc par `addrd` (D15, D38).
- Sauvegarde de l'état lu (avant toute future écriture) : `.tmp/backup/scimitar-state-*.txt`.

## Révision 1be3 (protocole Bragi)
Vérifié sur la souris de l'humain : USB `1b1c:1be3`, firmware 1.2.21, bootloader 0.1.4, USB high speed. Code : `crates/addr-device/src/bragi.rs`, sources ckb-next `bragi_*.c`, `dpi_bragi.c`, `led_bragi.c`.

| Interface | Rapports | Rôle |
|---|---|---|
| 0 | entrée sans id, 6 o : boutons (5 bits), X/Y 16 bits, molette | Pointeur (evdev), dans les deux modes |
| 1 | sans id, entrée + sortie 128 o (0xFF42 usage 1) | **Commandes et réponses** |
| 2 | sans id, entrée 64 o (0xFF42 usage 2) | Boutons du mode logiciel |
| 3 | `0x01` clavier NKRO, `0x02` Consumer | Nœud « Keyboard » : latéraux `KEY_1`…`KEY_EQUAL` (mode matériel) |

- Requête : 129 octets écrits sur l'interface 1 (`00` + `08 cmd …`). Réponse sur la même interface : `00 cmd status valeur…`, `status` 0 = succès, `05` = non pris en charge. Toutes les commandes répondent.
- Propriétés lues (`08 02 pp`, valeur [3..6] LE) : `01` polling (1 = 8 ms … 4 = 1 ms), `02` luminosité (1000), `03` mode, `07` angle snap, `11`/`12` VID/PID, `13` firmware (`01 02 15` = 1.2.21), `14` bootloader, `1f` masque des paliers (`1f`), `21`/`22` DPI X/Y courant, `96` polling max. Non pris en charge : `1e` (palier courant), couleurs des paliers, `41`, `44`. **Paliers enregistrés non lisibles.**
- Écritures vérifiées (`08 01 pp 00 LL HH`) :
  - `03` mode : `02` logiciel, `01` matériel. Volatile. Le mode logiciel tient > 15 min sans aucun message. Le retour au mode matériel rend DPI et éclairage du profil.
  - `21`/`22` DPI X/Y (mode logiciel) : relu aussitôt ; la valeur du mode matériel reste intacte.
  - `07` angle snap (mode logiciel).
  - `01` polling : **la souris se reconnecte** (~1 s, nouveau numéro USB) et garde la valeur.
- Éclairage (mode logiciel) : `08 0d 00 01 00` ouvre le handle 0 sur la ressource éclairage (`03` = déjà ouvert : fermer puis rouvrir), `08 06 00 0f 00 00 00` + R×5 G×5 B×5 écrit les couleurs, `08 05 01 00` ferme. Ordre des zones : logo, molette, avant, côté, indicateur DPI. Sans écriture, le mode logiciel garde l'éclairage affiché.
- Mode matériel : clics et molette sur le pointeur, latéraux sur « Keyboard », DPI± traités par la souris (paliers du profil, ex. 400 → 1500 → 4500).
- Mode logiciel : pointeur, clics gauche/droit, **clic molette** et molette restent sur l'interface 0 ; DPI± ne changent plus le DPI ; latéraux muets sur « Keyboard ». Rapport de l'interface 2 : `00 02 b0 b1 b2`, bit 0 gauche, 1 droit, 2 molette, 3 DPI arrière, 4 DPI avant, 5–16 latéraux 1–12. Aucun routage connu (équivalent de `07 40`) : le clic molette ne peut pas être détourné.
- Sauvegarde de l'état lu : `.tmp/backup/scimitar-1be3-state-*.txt`.
