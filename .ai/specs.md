# Specs fonctionnelles

## Glossaire
- **Loadout** (FR : « Loadout » ou « équipement ») : configuration complète pour un jeu (bindings, DPI, RGB, fenêtres associées). Règle : 1 jeu = 1 Loadout. Un Loadout « Défaut » sert au bureau.
- **Binding** : bouton physique → Action, avec un label.
- **Action** : ce qui se passe quand on appuie sur le bouton.

## Matériel
- 19 entrées physiques : clic gauche, clic droit (**jamais remappables**), et 17 remappables : 12 boutons latéraux, molette haut/bas/clic, DPI+/DPI−. Pas de bouton de profil (vérifié étape 1).
- Key Slider : bloc latéral déplaçable mécaniquement, aucun impact logiciel.
- Interfaces et codes émis : voir `protocol.md`. Les boutons latéraux émettent `KEY_1`…`KEY_EQUAL` sur un nœud evdev « Keyboard » distinct du pointeur : on peut le grab sans bloquer le pointeur. DPI± n'émettent rien (gérés par le firmware ; les remapper demandera le mode logiciel, étape 5).

## Binding
- `label` : texte libre (ex. « Grenade »), affiché dans l'UI.
- Actions (liste extensible) :
  - `Key` : une touche clavier, avec modificateurs éventuels (Ctrl, Shift, Alt, Super).
  - `MouseButton` : n'importe quel bouton souris, y compris clic gauche ou droit placé sur un autre bouton.
  - `Sequence` : liste de pas `{press|release|tap, key|button, delay_ms}`. Modes : une fois, répéter tant que le bouton est maintenu, bascule on/off, N fois.
  - `DpiUp`, `DpiDown`, `DpiCycle`, `DpiShift` (sniper, DPI temporaire tant que le bouton est maintenu).
  - `LoadoutNext`, `LoadoutPrev`, `LoadoutSet(id)`.
  - `Disabled`, `Default` (comportement d'origine).

## Layouts clavier (critique)
- Les touches sont stockées en **position physique** (keycode evdev, ex. `KEY_Q`), jamais en caractère. Une touche de jeu correspond à une position (les jeux lisent les scancodes).
- L'affichage traduit cette position dans le layout actif via `xkbcommon`. Exemple : `KEY_Q` s'affiche « A » en AZERTY et « Q » en QWERTY.
- Saisie dans l'UI : « appuyer sur la touche » (capture du keycode) ou choix dans un clavier visuel rendu selon le layout actif.
- Détection du layout : KDE (D-Bus `org.kde.keyboard` / `kxkbrc`), sinon `localectl`/`XKB_DEFAULT_*`, sinon réglage manuel. Suivre les changements de layout à chaud.
- Une séquence de type « texte » convertit chaque caractère en keycode + modificateurs selon le layout actif au moment de l'exécution.
- Tests obligatoires : AZERTY fr, QWERTY us, QWERTZ de.

## DPI
- Jusqu'à 5 paliers par Loadout (valeur 100 à 18000, par pas de 50 ou 100 selon le protocole), plus un palier sniper.
- Couleur de l'indicateur par palier. Polling rate : 125/250/500/1000 Hz.

## RGB
- Zones à confirmer (logo, molette, côté, DPI…). Effets : statique, respiration, spectre, éteint, extensibles.

## Détection de fenêtre (très important)
- Chaque Loadout porte une liste de règles `window_class` (ex. `steam_app_1234`, `cs2`). Quand la fenêtre active correspond, le Loadout est appliqué, puis le précédent ou « Défaut » revient quand on la quitte (option).
- Sous Wayland, seul le compositeur connaît la fenêtre active. Backend KDE : script KWin qui appelle `addrd` en D-Bus sur `windowActivated`. C'est un événement, pas du polling. Backends futurs : X11, Hyprland, Sway, GNOME.
- Changer de Loadout = recharger le moteur logiciel en mémoire (instantané). Les écritures en mémoire interne ne se font qu'au changement de Loadout, pas à chaque frappe, et seulement si les données diffèrent, pour limiter l'usure.

## Loadouts
- CRUD, duplication, renommage, Loadout actif.
- Export/import : fichier `.toml` autonome (schema_version, sans chemin absolu). L'import valide le fichier et refuse proprement s'il est invalide. Il gère les conflits de nom.

## Extensibilité
De nouvelles options et pages arriveront. Toute nouvelle fonction ajoute : une variante d'enum ou un champ `Option`/`#[serde(default)]` (les vieux fichiers restent lisibles), et une page/section UI enregistrée dans le registre de pages.
