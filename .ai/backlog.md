# Backlog
Une entrée = une fonctionnalité ou une correction = un agent (une conversation).
Pas de tache terminée, la tache est supprimée dans le dernier commit.

## Idées

### Remodeler l'architecture pour faciliter les ajouts (refactor, aucun changement visible)
Branche `refactor/architecture`. **Comportement strictement identique** : mêmes fichiers, même format, même contrat D-Bus, mêmes octets envoyés à la souris. Aucune nouvelle dépendance. Une phase = un ou plusieurs commits, `scripts/check.sh` vert à la fin de chaque phase. Ordre : du moins risqué (déplacements de code) au plus risqué (protocole matériel). Si la conversation ne suffit pas : `progress.md` entre deux phases.

**Constat de l'audit** (décembre 2026, 31 700 lignes) :
- Ajouter une action touche ~11 fichiers (`DpiCycle` : 13, `LoadoutSet` : 11). L'identifiant texte (`"dpi_cycle"`) est réécrit à la main dans 4 endroits : nom serde (`action.rs`, `rename_all`), `editor::Kind` + `IDS` (GUI), `names.slint` (3 fois : `kind`, `summary`, `kinds`), parseur de `addr-cli/src/bind.rs`. Un oubli ne casse rien à la compilation.
- Le choix 1b8b/1be3 (`Protocol::Nxp`/`Bragi`) est refait dans 8 fichiers : la CLI a son propre enum `Mouse` (`cli/mouse.rs`, 12 `match` dans `dpi.rs`, `rgb.rs`, `polling.rs`, `probe.rs`), le démon le sien (`apply::ModelApplier`, `apply::fixed_buttons`, `open_transport` ×2). `architecture.md` dit « Nouvelle souris = entrée de MODELS » : c'est faux aujourd'hui.
- Fichiers géants touchés par presque toute fonctionnalité : `gui/src/client.rs` (1 185 lignes, 18 commandes dans une seule boucle), `gui/src/pages.rs` (1 135 lignes, toutes les pages mélangées), `core/src/store.rs` (1 086 lignes : Loadouts, config, sauvegardes, import). Au-delà de 300 lignes, un agent ne peut plus les lire en entier (règle de `AGENTS.md`) ; ils provoquent aussi des conflits entre branches parallèles.
- « Démon présent → D-Bus, sinon fichiers » (`SetActiveLoadout`, `Reload`) est codé deux fois : `cli/src/bus.rs` et `gui/src/client.rs`.

**Phase 1 — découper `addr-gui/src/pages.rs`** en `src/pages/` : `mod.rs` (`Pages`, `Shared`, `connect`, `on_snapshot`, `refresh`, `sync_rows`, conversions communes), `loadouts.rs` (+ règles de fenêtre), `export.rs`, `editor.rs` (`open_editor`, `save`, `read_draft`, étapes), `recorder.rs` (`bind_recorder`), `lighting.rs`, `dpi.rs`. Les tests suivent leur code.
- Pourquoi : calqué sur `ui/pages/*.slint`, un agent qui touche la page RGB ne lit que `pages/lighting.rs` + `lighting.slint`. Simple déplacement : risque quasi nul, le compilateur vérifie tout.

**Phase 2 — découper `addr-gui/src/client.rs`** en `src/client/` : `mod.rs` (`spawn`, `Client::run` : la boucle `select!` ne fait plus qu'aiguiller), `types.rs` (`Command`, `Update`, `Snapshot`, `ErrorKind`, `Notice`, `display_order`), puis un module par domaine de commandes : `daemon.rs` (démarrer/arrêter/relancer, `is_restarted`, `is_outdated`), `loadouts.rs` (sélection, `Edit`, `publish`), `files.rs` (import, export, image, sauvegarde, restauration, dialogue de fichiers), `capture.rs` (capture de fenêtre), `settings.rs` (réglages, autostart, tray).
- Pourquoi : une nouvelle commande = une variante dans `types.rs`, une ligne d'aiguillage, une fonction dans le bon module. Garder un seul thread et une seule boucle (D57, D59) : on ne change que l'emplacement du code, pas le modèle de concurrence.

**Phase 3 — découper `addr-core/src/store.rs`** en `store/` : `mod.rs` (`Store`, `open`, chemins, `write`, `read_limited`), `loadouts.rs` (CRUD, noms et identifiants libres), `config.rs`, `backup.rs` (sauvegarde/restauration), `import.rs` (`import_any_file`, `import_str`, `export`, rapports). Blocs `impl Store` répartis par fichier ; API publique **inchangée** (`addr_core::Store` reste le point d'accès unique, D24).
- Pourquoi : quatre responsabilités indépendantes dans un fichier ; aucun appelant à modifier.

**Phase 4 — une seule source pour les identifiants d'actions** (`addr-core/src/action.rs`) : `pub enum ActionKind` (sans données) + `ActionKind::ALL`, `id()` (même texte que le tag serde, vérifié par un test aller-retour), `from_id()`, et `Action::kind()`. Le `match` de `Action::kind()` dans `addr-core` est exhaustif malgré `#[non_exhaustive]` (qui ne vaut qu'hors de la crate) : le compilateur force la mise à jour à chaque nouvelle variante.
- GUI : `editor::Kind` et `IDS` remplacés par `ActionKind` (le brouillon garde ses champs propres). Test qui lit `names.slint` (comme `english_translation_is_complete` lit les `.slint`) et vérifie que chaque `ActionKind::id()` y apparaît dans `kind`, `summary` et `kinds`.
- CLI : `bind.rs` utilise `ActionKind::from_id` pour reconnaître le type ; seuls les arguments restent propres à la CLI.
- Écarté : `strum` ou une macro dérivée (dépendance de plus pour ~15 lignes) ; générer `names.slint` (les phrases doivent rester dans Slint, D55).
- Résultat attendu : nouvelle action = variante dans `Action` (le compilateur liste ensuite les endroits : `kind()`, moteur de remap, éditeur), section dans `editor.slint`, phrases dans `names.slint` (le test le rappelle). Mettre à jour la recette « Nouvelle action » de `architecture.md`.

**Phase 5 — trait commun aux souris dans `addr-device`** (seule phase qui touche le matériel) :
- `pub trait Mouse` : capacités de commande indépendantes du mode des boutons, utilisées par la CLI et le démon : `drain`, `polling_rate`/`set_polling_rate`, lecture/écriture des DPI actifs, couleurs actives, couleurs enregistrées (`stored_lighting`, `save_lighting`), `fixed_buttons()` (déplacé depuis `daemon/apply.rs`). Implémenté par `nxp` (sur `HidrawTransport`) et `bragi` (sur `BragiHidraw`) ; capacité absente = `Err(Unsupported)` ou `Option`, pas de `match` sur le modèle chez l'appelant.
- `addr_device::open(&DetectedDevice) -> Result<Box<dyn Mouse>>` : **seul** endroit qui choisit selon `Model::protocol`. Supprime `cli/mouse.rs::Mouse`, les deux `open_transport` du démon, les `match` de `cli/{dpi,rgb,polling,probe}.rs`.
- Trait plutôt qu'enum : extensible sans toucher aux appelants (règle « traits, registres » de `AGENTS.md`) ; le coût d'un appel virtuel est négligeable (aucune de ces opérations n'est dans le chemin chaud du remap, qui passe par `remap::Engine` et uinput).
- **Ne pas fusionner** `apply.rs`/`apply_bragi.rs` ni `dpi.rs`/`dpi_bragi.rs` : leurs modes d'interception diffèrent vraiment (NXP : mode matériel/logiciel par bouton, routage du clic molette, D38 ; Bragi : paliers tenus par le démon en mode logiciel, D70). Ils utilisent le trait pour les capacités communes, et gardent leur transport concret pour le reste. `ModelApplier` reste l'aiguillage du démon, construit à partir de `Model::protocol` en un seul endroit.
- Sécurité matérielle : avant la phase, tests « golden » avec un faux transport qui enregistre les paquets envoyés par le code actuel pour chaque opération (polling, DPI, couleurs, sauvegarde des couleurs, `07 04 01`) ; après la phase, les mêmes tests doivent produire **exactement** les mêmes octets. Aucune commande nouvelle (D18).
- Validation : `check.sh`, mémoire du démon avec le profil `daemon` (budget < 5 Mo, D63), puis test matériel : `scripts/protocols/scimitar-bragi.sh` si 1be3 branchée ; pour 1b8b, protocole court sur `lib.sh` (polling, DPI, couleurs, `addr rgb save`, remap d'un latéral).
- Docs : `architecture.md` (« Nouvelle souris = entrée de MODELS + implémentation de `Mouse` »), règle dans `rules.md` « choix selon le modèle seulement dans `addr-device` » + décision `D92`.

**Phase 6 (si le temps le permet) — client commun « démon ou fichiers »** dans `addr-ipc` : `set_active(store, conn, id)` (D-Bus `SetActiveLoadout` si le démon répond, sinon `Store::set_active`) et `notify_reload(conn)`, utilisés par `cli/src/bus.rs` et `gui/src/client.rs`.
- Pourquoi : la règle « `addr loadout use` passe par `SetActiveLoadout`, le reste appelle `Reload` » vit en un seul endroit, à côté du contrat D-Bus (D29).

**Hors périmètre** : moteur de remap (`remap::engine`, testé, chemin chaud), découpage en nouvelles crates (aucun gain, temps de compilation en plus), format des Loadouts, contrat D-Bus, `.slint` (sauf le test de la phase 4).

## A corriger
