// Script KWin d'ADDR : signale la fenêtre active au démon addrd (D-Bus de session).
// Il est intégré au binaire addrd, qui le charge dans KWin au démarrage et le retire à
// l'arrêt (org.kde.kwin.Scripting) : rien à installer ni à activer.
// Piloté par l'événement windowActivated : aucun polling.

var last = null;

function report(window) {
    // Panneau, menu, notification, OSD : on garde le Loadout de la fenêtre précédente.
    if (window && window.specialWindow && !window.desktopWindow) {
        return;
    }
    // Aucune fenêtre ou bureau vide : classe vide (le démon revient au Loadout de base).
    var app = window && !window.desktopWindow;
    var cls = app ? String(window.resourceClass) : "";
    var name = app ? String(window.resourceName) : "";
    var key = cls + "\n" + name;
    if (key === last) {
        return;
    }
    last = key;
    callDBus("io.github.adamrse.Addr", "/io/github/adamrse/Addr",
             "io.github.adamrse.Addr1", "WindowActivated", cls, name);
}

workspace.windowActivated.connect(report);
// Fenêtre déjà active au chargement (démarrage du démon, redémarrage de KWin).
report(workspace.activeWindow);
