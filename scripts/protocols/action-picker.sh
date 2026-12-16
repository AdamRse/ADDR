#!/bin/bash
# Protocole de test : choix de l'action par icônes dans l'éditeur d'un bouton.
# Lance la version de développement (scripts/dev-run.sh) sur une COPIE de ta configuration :
# tes vrais Loadouts ne sont pas touchés. Le démon installé est relancé à la fin.
SLUG=action-picker TOTAL=6
. "$(dirname "$0")/lib.sh"
DEV=

restore() {
    if [ -n "$DEV" ]; then
        kill -TERM "$DEV" 2>/dev/null
        wait "$DEV" 2>/dev/null
        echo "Interface de test fermée, démon installé relancé."
    fi
}

echo "But : vérifier le nouveau choix d'action (icônes) de l'éditeur de bouton. Durée : ~3 min."
echo "Pas de sudo. Compilation puis ouverture de l'interface de test (copie de ta configuration)…"
"$ROOT/scripts/dev-run.sh" < <(sleep 3600) > "$OUT/run.log" 2>&1 &
DEV=$!
# Attend la fin du lancement (ou l'échec du script), 5 min au plus.
timeout 300 bash -c 'until grep -q "Appuyez sur Entrée" "$0" || ! kill -0 "$1" 2>/dev/null; do sleep 1; done' "$OUT/run.log" "$DEV"
kill -0 "$DEV" 2>/dev/null || { echo "Échec du lancement : voir outputs/run.log"; exit 1; }

ask "Icônes" \
    "Dans l'interface ouverte, page « Boutons », clique sur « Latéral 1 » pour ouvrir son éditeur." \
    "Sous « Action », vois-tu 8 icônes sur UNE ligne, chacune avec un petit texte dessous (D'origine, Désactivé, Touche, Souris, Macro, DPI, Loadout, Commande) ?"
ask "Sélection" \
    "Regarde l'icône de l'action actuelle de ce bouton." \
    "Est-elle (seule) de la couleur du thème, entourée d'un cercle de cette couleur, les autres en gris ?"
ask "Groupe DPI" \
    "Clique une fois sur l'icône « DPI »." \
    "Un menu déroulant « Choisir l'action… » apparaît-il dessous, avec 4 choix (Palier suivant, Palier précédent, Paliers en boucle, Sniper) ?"
ask "Variante manquante" \
    "Sans rien choisir dans ce menu, clique sur « Enregistrer »." \
    "Un message rouge « Choisissez l'action DPI dans le menu. » s'affiche-t-il, l'éditeur restant ouvert ?"
ask "Variante" \
    "Choisis « Sniper (tant que maintenu) » dans le menu, puis clique sur l'icône « Loadout » puis sur « Touche »." \
    "Le réglage « DPI précis » est-il apparu avec Sniper, puis le menu Loadout (3 choix) avec Loadout, puis la capture de touche avec Touche ?"
ask "Survol et lisibilité" \
    "Passe la souris sur les icônes non choisies, puis clique sur « Annuler »." \
    "Le survol éclaircit-il l'icône, et l'ensemble te paraît-il lisible et plus clair qu'avant ?"
