# Protocole HID — Scimitar RGB Elite

À remplir à l'étape 1. N'écrire ici que ce qui a été vérifié sur la souris (marquer `[hypothèse]` sinon).

## Identité
- USB `1b1c:1b8b`. 2 nœuds hidraw. Interfaces, usage pages et taille des rapports : TODO.

## Sources de référence (lire, ne pas copier le code)
- ckb-next : `src/daemon/` (Scimitar Elite pris en charge, protocole « NXP » des périphériques Corsair).
- OpenRGB : contrôleurs des périphériques Corsair.
- Noyau Linux `drivers/hid/hid-corsair.c` (correctif de descripteur pour la Scimitar PRO).
- Secours : capture USB sous Windows + iCUE (USBPcap/Wireshark). Demander à l'humain s'il a accès à Windows.
- Observation sous Linux : `usbmon` + Wireshark.

## Commandes
| But | Rapport (hex) | Réponse | Vérifié |
|---|---|---|---|

## Capacités de la mémoire interne
TODO : remaps, macros, nombre de slots, DPI, RGB. Ce qui manque passe par le démon.
