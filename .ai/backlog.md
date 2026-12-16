# Backlog
Une entrée = une fonctionnalité ou une correction = un agent (une conversation).
Pas de tache terminée, la tache est supprimée dans le dernier commit.

## Idées

## A corriger
- **Améliorer la sélection de l'action** dans le menu boutons, lorsqu'on paramètre un bouton. Le menu déroulant "select" des actions est peu intuitif, trop surchargé. Sans doute remplacer par des icônes et des menu déroulants "select" avec moins d'options, et regroupées. Par exemple, menu déroulant pour les actions "DPI", pour les loadouts (précédents, suivants, activer). Le reste avec des icônes cliquables, les icônes sélectionnées seront de la couleur du thème choisi dans les options, et entouré d'une bordure ronfe de la couleur du thème. Un tout petit texte en dessous labellise les icônes.
  - **Icônes prêtes** dans `images/icons/actions/` (PNG 256×256, blanc uni sur fond transparent, sans bordure). Les teinter avec `colorize` (`Theme.accent` si sélectionnée, `Theme.text-muted` sinon), comme `sidebar-128.png` dans `ui/app.slint`. Correspondance avec `ActionKind` (`addr-core/src/action.rs`) :
    - `action-disabled.png` : `Disabled` (Désactivé)
    - `action-default.png` : `Default` (Comportement d'origine)
    - `action-key.png` : `Key` (Touche clavier)
    - `action-mouse-button.png` : `MouseButton` (Bouton souris)
    - `action-sequence.png` : `Sequence` (Séquence, macro)
    - `action-dpi.png` : `DpiUp`, `DpiDown`, `DpiCycle`, `DpiShift` (une icône, les 4 choix dans un menu déroulant)
    - `action-loadout.png` : `LoadoutNext`, `LoadoutPrev`, `LoadoutSet` (une icône, les 3 choix dans un menu déroulant)
    - `action-command.png` : `Exec` (Lancer une commande)
