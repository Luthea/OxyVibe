//! Every word shown on screen, in both languages.
macro_rules! texts {
    ($($name:ident: $fr:expr, $en:expr;)*) => {
        pub struct Text {
            $(pub $name: &'static str,)*
            pub simple: [&'static str; 3],
            pub kinds: [&'static str; 5],
            /// Same order as `Action::ALL`.
            pub actions: [&'static str; 5],
        }
        pub static FR: Text = Text {
            actions: ["Activer / couper", "Avant / après", "Préréglage suivant", "Préréglage précédent", "Ouvrir OxyVibe"],
            $($name: $fr,)*
            simple: ["Basses", "Médiums", "Aigus"],
            kinds: ["Cloche", "Plateau grave", "Plateau aigu", "Passe-haut", "Passe-bas"],
        };
        pub static EN: Text = Text {
            actions: ["Turn on / off", "Before / after", "Next preset", "Previous preset", "Open OxyVibe"],
            $($name: $en,)*
            simple: ["Bass", "Mids", "Treble"],
            kinds: ["Bell", "Low shelf", "High shelf", "High-pass", "Low-pass"],
        };
    };
}

pub fn of(french: bool) -> &'static Text {
    if french { &FR } else { &EN }
}

texts! {
    favorite: "Mettre en favori", "Add to favourites";
    unfavorite: "Retirer des favoris", "Remove from favourites";
    language: "Langue", "Language";
    language_auto: "Comme Windows", "Like Windows";
    wall: "Fond d'écran d'OxyVibe", "OxyVibe wallpaper";
    wall_pick: "Choisir un fichier…", "Choose a file…";
    wall_change: "Changer…", "Change…";
    wall_none: "Retirer", "Remove";
    wall_help: "Image, GIF ou vidéo, MP4 par exemple. Le fichier reste à sa place : ne le supprime pas.",
        "Picture, GIF or video, such as MP4. The file stays where it is: do not delete it.";
    wall_loading: "Chargement…", "Loading…";
    wall_missing: "Fichier introuvable. Il a peut-être été déplacé ou supprimé.", "File not found. It may have been moved or deleted.";
    wall_bad: "Windows ne peut pas afficher ce fichier. Essaie une image JPG ou PNG, ou une vidéo MP4 (H.264).",
        "Windows cannot show this file. Try a JPG or PNG picture, or an MP4 (H.264) video.";
    wall_saving: "Animation en pause pour économiser l'énergie. Choisis « Jamais » plus bas pour la garder.",
        "Animation paused to save energy. Choose \"Never\" below to keep it.";
    wall_calm: "Animation en pause : « Animations réduites » est activé dans l'apparence.",
        "Animation paused: \"Reduced animations\" is on in Appearance.";
    wall_clearness: "Visibilité du fond", "Wallpaper visibility";
    outputs: "Sorties audio", "Audio outputs";
    default: "Par défaut", "Default";
    no_device: "Aucune sortie audio active", "No active audio output";
    preamp: "Préampli", "Preamp";
    boost: "Bass boost", "Bass boost";
    balance: "Balance", "Balance";
    protection: "Anti-saturation", "Clipping guard";
    protection_on: "active", "active";
    protection_off: "minimale", "minimal";
    on: "Activé", "On";
    off: "Coupé", "Off";
    compare: "Écouter l'original", "Hear the original";
    comparing: "Son d'origine…", "Original sound…";
    reset: "Tout remettre à zéro", "Reset everything";
    activate_title: "Activer OxyVibe sur cette sortie", "Turn OxyVibe on for this output";
    activate_body: "Windows demandera ton accord. Le son sera coupé quelques secondes. Les effets du fabricant sont conservés.",
        "Windows will ask for your permission. Sound stops for a few seconds. The manufacturer's effects are kept.";
    activate: "Activer", "Turn on";
    update_title: "Nouvelle version du moteur audio", "New version of the audio engine";
    update_body: "Windows demandera ton accord. Le son sera coupé quelques secondes. Tes réglages sont conservés.",
        "Windows will ask for your permission. Sound stops for a few seconds. Your settings are kept.";
    update: "Mettre à jour", "Update";
    working: "Installation…", "Installing…";
    refused: "Demande refusée : rien n'a été modifié.", "Permission refused: nothing was changed.";
    failed: "L'opération a échoué. Tes réglages audio ont été remis en place.",
        "Something went wrong. Your audio settings were put back.";
    remove: "Retirer de cette sortie", "Remove from this output";
    playing: "Le moteur traite le son", "The engine is processing sound";
    ready: "Moteur prêt, en attente de son", "Engine ready, waiting for sound";
    not_installed: "Moteur non activé sur cette sortie", "Engine not active on this output";
    hint: "Double-clic : remettre à zéro  ·  Molette : réglage fin", "Double-click: reset  ·  Wheel: fine tuning";
    hint_nodes: "Double-clic sur la courbe : ajouter  ·  Clic droit : retirer  ·  Molette : largeur",
        "Double-click the curve: add  ·  Right-click: remove  ·  Wheel: width";

    mode_simple: "Simple", "Simple";
    mode_advanced: "Avancé", "Advanced";
    sliders: "Curseurs", "Sliders";
    knobs: "Boutons", "Knobs";
    curve: "Courbe", "Curve";
    more_bands: "bandes du mode Avancé sont aussi actives", "Advanced mode bands are also active";
    one_band: "bande du mode Avancé est aussi active", "Advanced mode band is also active";
    show_bands: "Les afficher", "Show them";
    freq: "Fréquence", "Frequency";
    gain: "Gain", "Gain";
    width: "Finesse (Q)", "Sharpness (Q)";
    add_band: "Ajouter", "Add";
    remove_band: "Retirer", "Remove";
    too_many: "20 bandes au maximum.", "20 bands at most.";
    no_room: "Les 20 bandes sont prises : basses, médiums et aigus restent dans le mode Simple.",
        "All 20 bands are in use: bass, mids and treble stay in Simple mode.";
    no_band: "Aucune bande. Double-clique sur la courbe pour en ajouter une.",
        "No band. Double-click the curve to add one.";

    clearness: "Niveau de transparence", "Transparency level";
    clearness_reset: "Par défaut", "Default";
    blur: "Flouter ce qui est derrière", "Blur what is behind";
    prefs: "Réglages", "Settings";
    tray: "Garder OxyVibe dans les icônes cachées", "Keep OxyVibe in the hidden icons";
    tray_note: "Fermer la fenêtre ne quitte plus l'application.", "Closing the window no longer quits the app.";
    mini: "Mini-panneau au clic sur l'icône", "Mini panel when the icon is clicked";
    startup: "Lancer OxyVibe avec Windows", "Start OxyVibe with Windows";
    startup_note: "L'égaliseur fonctionne même sans cela.", "The equalizer works even without this.";
    mini_home: "Remettre le mini-panneau près de l'icône", "Put the mini panel back next to the icon";
    saver: "Économie d'énergie", "Energy saving";
    saver_auto: "Sur batterie", "On battery";
    saver_always: "Toujours", "Always";
    saver_never: "Jamais", "Never";
    saver_note: "Fige le fond animé, ralentit le spectre et l'arrête quand tu utilises une autre fenêtre. Le son ne change pas.",
        "Freezes the animated wallpaper, slows the spectrum down and stops it while you use another window. The sound does not change.";
    pin: "Garder au premier plan", "Keep on top";
    shortcuts: "Raccourcis clavier, partout dans Windows", "Keyboard shortcuts, everywhere in Windows";
    shortcut_none: "Aucun", "None";
    shortcut_wait: "Appuie sur les touches…", "Press the keys…";
    shortcut_help: "Utilise Ctrl, Alt ou Windows avec une autre touche, ou une touche F1 à F24. Échap annule.",
        "Use Ctrl, Alt or Windows with another key, or a key from F1 to F24. Esc cancels.";
    shortcut_taken: "Raccourci déjà utilisé par un autre programme.", "This shortcut is already used by another program.";
    shortcut_twice: "Ce raccourci sert déjà à une autre action.", "This shortcut is already used for another action.";
    startup_title: "Lancer OxyVibe avec Windows ?", "Start OxyVibe with Windows?";
    startup_body: "OxyVibe attendra dans les icônes cachées, pour garder le mini-panneau et les raccourcis. L'égaliseur fonctionne de toute façon.",
        "OxyVibe will wait in the hidden icons, to keep the mini panel and the shortcuts. The equalizer works either way.";
    yes: "Oui", "Yes";
    no: "Non", "No";
    open_app: "Ouvrir OxyVibe", "Open OxyVibe";
    menu_power: "Égaliseur activé", "Equalizer on";
    menu_quit: "Quitter", "Quit";
    still_here: "OxyVibe reste ouvert", "OxyVibe is still open";
    still_here_body: "Tu le retrouves dans les icônes cachées. Clic droit sur l'icône pour quitter.",
        "You can find it in the hidden icons. Right-click the icon to quit.";
    new_device: "Nouvelle sortie audio", "New audio output";
    new_device_body: "Clique ici pour activer l'égaliseur dessus :", "Click here to turn the equalizer on for it:";
    save_first: "Changements non enregistrés", "Unsaved changes";
    save_first_body: "Enregistre ton réglage dans OxyVibe avant de changer de préréglage.",
        "Save your sound in OxyVibe before changing preset.";

    updates: "Chercher les mises à jour", "Look for updates";
    update_check: "Vérifier maintenant", "Check now";
    update_checking: "Recherche…", "Checking…";
    update_none: "OxyVibe est à jour", "OxyVibe is up to date";
    update_offline: "GitHub est injoignable, réessayer", "GitHub cannot be reached, try again";
    update_found: "Nouvelle version", "New version";
    update_click: "Clique ici pour l'installer.", "Click here to install it.";
    update_later: "Plus tard", "Later";
    update_loading: "Téléchargement…", "Downloading…";
    update_failed: "La mise à jour a échoué. Rien n'a été modifié.", "The update failed. Nothing was changed.";

    setup_install: "Installer OxyVibe", "Install OxyVibe";
    setup_update: "Mettre à jour OxyVibe", "Update OxyVibe";
    setup_ready: "OxyVibe est prêt", "OxyVibe is ready";
    setup_ready_body: "Tu le retrouves dans le menu Démarrer et dans les icônes cachées.",
        "You can find it in the Start menu and in the hidden icons.";
    setup_partly: "OxyVibe est installé, mais le moteur audio n'a pas pu être activé. Tes réglages audio ont été remis en place. Tu peux réessayer depuis OxyVibe.",
        "OxyVibe is installed, but the audio engine could not be turned on. Your audio settings were put back. You can try again from OxyVibe.";
    setup_devices: "Sorties sur lesquelles activer l'égaliseur", "Outputs to turn the equalizer on for";
    setup_options: "Options", "Options";
    setup_desktop: "Créer un raccourci sur le bureau", "Create a desktop shortcut";
    setup_note: "Windows demandera ton accord. Le son peut se couper quelques secondes. Tes préréglages et les effets du fabricant sont conservés.",
        "Windows will ask for your permission. Sound may stop for a few seconds. Your presets and the manufacturer's effects are kept.";
    setup_go: "Installer", "Install";
    setup_working: "En cours…", "Working…";
    setup_launch: "Ouvrir OxyVibe", "Open OxyVibe";
    setup_close: "Fermer", "Close";
    setup_failed: "L'installation a échoué. Ferme OxyVibe s'il est ouvert, puis réessaie.",
        "The installation failed. Close OxyVibe if it is open, then try again.";
    setup_remove: "Désinstaller OxyVibe", "Uninstall OxyVibe";
    setup_remove_body: "L'égaliseur sera retiré de toutes tes sorties et tes réglages audio d'origine remis en place. Le son sera coupé quelques secondes.",
        "The equalizer will be removed from all your outputs and your original audio settings put back. Sound will stop for a few seconds.";
    setup_keep: "Garder mes préréglages", "Keep my presets";
    setup_remove_go: "Désinstaller", "Uninstall";
    setup_removed: "OxyVibe est désinstallé", "OxyVibe is uninstalled";
    setup_removed_body: "Ton son est revenu à l'état d'origine. Merci d'avoir essayé OxyVibe !",
        "Your sound is back to its original state. Thank you for trying OxyVibe!";
    setup_remove_failed: "La désinstallation a échoué. Tu peux réessayer.", "The removal failed. You can try again.";

    look: "Apparence", "Appearance";
    style: "Style", "Style";
    style_club: "Boîte de nuit", "Nightclub";
    style_sober: "Sobre", "Sober";
    style_studio: "Studio", "Studio";
    colors: "Couleurs", "Colours";
    colors_auto: "Comme Windows", "Like Windows";
    colors_light: "Clair", "Light";
    colors_dark: "Sombre", "Dark";
    accent: "Couleur d'accent", "Accent colour";
    accent_reset: "Couleur du style", "Style colour";
    spectrum: "Spectre en direct", "Live spectrum";
    spectrum_bars: "Barres", "Bars";
    spectrum_wave: "Vague", "Wave";
    halo: "Halo sur les basses", "Glow on the bass";
    backdrop: "Transparence", "Transparency";
    backdrop_wallpaper: "Fond Windows", "Windows wallpaper";
    backdrop_live: "En direct", "Live";
    backdrop_solid: "Aucune", "None";
    spectrum_off: "Aucun", "None";
    calm: "Animations réduites, sans flashs", "Reduced animations, no flashes";
    presets: "Préréglages", "Presets";
    unsaved: "Réglage personnel", "Custom sound";
    modified: "modifié", "edited";
    save: "Enregistrer", "Save";
    save_as: "Enregistrer sous…", "Save as…";
    import: "Importer…", "Import…";
    export_all: "Tout exporter…", "Export all…";
    rename: "Renommer", "Rename";
    duplicate: "Dupliquer", "Duplicate";
    export: "Exporter…", "Export…";
    delete: "Supprimer", "Delete";
    use_on: "Utiliser sur", "Use on";
    copy: "copie", "copy";
    mine: "perso", "mine";
    my_sound: "Mon réglage", "My sound";
    pack_name: "Mes préréglages OxyVibe", "My OxyVibe presets";
    nothing_to_export: "Tu n'as pas encore créé de préréglage.", "You have no preset of your own yet.";

    saved: "Enregistré", "Saved";
    imported: "Importé", "Imported";
    exported: "Exporté", "Exported";
    applied: "Appliqué", "Applied";
    write_failed: "Impossible d'écrire le fichier.", "The file could not be written.";
    no_window: "Windows n'a pas pu ouvrir la fenêtre de fichiers.", "Windows could not open the file window.";
    bad_file: "Ce fichier n'est pas un préréglage lisible.", "This file is not a readable preset.";
    unreadable: "Impossible de lire ce fichier.", "This file could not be read.";
    too_recent: "Ce préréglage vient d'une version plus récente d'OxyVibe.", "This preset was made by a newer OxyVibe.";
    graphic_eq: "Ce format n'est pas pris en charge : choisis le fichier « ParametricEQ » d'AutoEq.",
        "This format is not supported: pick AutoEq's \"ParametricEQ\" file.";
    too_many_bands: "Ce fichier contient plus de 20 bandes.", "This file has more than 20 bands.";

    unsaved_title: "Enregistrer tes changements ?", "Save your changes?";
    unsaved_body: "Le réglage actuel n'est pas enregistré. Sans enregistrement, il sera perdu.",
        "The current sound is not saved. It will be lost otherwise.";
    discard: "Abandonner", "Discard";
    cancel: "Annuler", "Cancel";
    name_title: "Nom du préréglage", "Preset name";
    delete_title: "Supprimer ce préréglage ?", "Delete this preset?";
    delete_body: "Il sera supprimé définitivement. Le son actuel ne change pas.",
        "It will be deleted for good. The current sound does not change.";
}
