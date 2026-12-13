# Backlog
Une entrée = une fonctionnalité ou une correction = un agent (une conversation).
Pas de tache terminée, la tache est supprimée dans le dernier commit.

## Idées
- **Couche secondaire (« shift »)** : une action `Layer` qui, tant que le bouton est maintenu, active un second jeu de bindings sur les autres boutons (12 latéraux → 24 actions). Section optionnelle `[layer.bindings]` dans le Loadout, onglet « Couche 2 » sur la page Boutons.
- **Appui long et double appui** : une action différente selon que le bouton est tapé, tenu (> N ms) ou tapé deux fois. Tâche tokio avec un minuteur (pas de polling), délai réglable par Loadout.
- **Menu de la zone de notification** : liste des Loadouts (le Loadout actif coché) pour en changer sans ouvrir la fenêtre, entrée « Mettre le remap en pause ». L'infobulle de l'icône indique le Loadout actif et le DPI.
- **Pause du remap** : commande `addr pause|resume` (D-Bus) qui rend tous les boutons à leur comportement d'origine sans arrêter le démon (utile sur le bureau ou pour dépanner). Le grab est libéré pendant la pause.
- **Bulle au changement de DPI et de Loadout manuel** : réutiliser l'option `notifications` pour afficher le DPI (palier, valeur) et le Loadout choisi par un bouton (`LoadoutNext`…), avec une option séparée pour chacun.
- **Testeur de boutons** dans la page Boutons : le bouton pressé sur la souris s'allume sur le schéma et le sélectionne. Permet de trouver « quel bouton est le 7 » sans compter. Événements du démon par signal D-Bus, émis seulement quand la page est ouverte.
- **Copier/coller un binding** : clic droit sur un bouton du schéma → Copier, Coller, Coller dans un autre Loadout, Échanger avec… ; aussi `addr bind --copy-from`.
- **Complétion du shell et page de manuel** : `clap_complete` (bash, zsh, fish) et `clap_mangen`, générés au build du `.deb` et installés dans les dossiers standard. Complétion dynamique des identifiants de Loadout si possible.
- **Paquets pour Arch (AUR) et Fedora (RPM)** : `PKGBUILD` et `.spec` tirés de `build-deb.sh` (mêmes fichiers, règle udev, service). Construits par GitHub Actions comme le `.deb`.
- **Mode embarqué (exploration)** : étudier s'il est possible d'écrire les remaps simples (touche → touche) dans la mémoire de la souris pour qu'ils marchent sans démon (autre PC, Windows). Lecture seule et documentation dans `protocol.md` d'abord (captures iCUE si besoin) ; aucune écriture sans décision de l'humain.

# A corriger
- **améliorer l'apperçu graphique de la souris** dans le menu RGB. On va utiliser une image PNG transparente qui masquera les blocs de zone actives, On place l'image devant les zones dynamique, ce qui donnera l'illusion que l'image change de couleur sur chaque zone dynamiquement. Je donnerai les coordonées exactes des zones par rapport au top left de l'image (X:0 Y:0 pour les zones). l'image doit être en 7:12.
