============================================================
  OXYVIBE
  L'égaliseur pour Windows, coloré, rapide et gratuit
============================================================

OxyVibe règle le son de ton PC : basses, médiums, aigus, et
bien plus si tu veux aller loin. Il agit sur tout ce que tu
écoutes : musique, jeux, films, appels.

  Version           0.10.0
  Système           Windows 11 (64 bits)
                    Windows 10 22H2 : prévu, pas encore testé
  Langues           français et anglais
  Prix              gratuit
  Licence           GPL-3.0 (logiciel libre)
  Site              https://luthea.github.io/OxyVibe
  Code source       https://github.com/Luthea/OxyVibe


CE QUE FAIT OXYVIBE
------------------------------------------------------------

  LE SON
  - Mode Simple : trois réglages, basses, médiums et aigus.
  - Mode Avancé : jusqu'à 20 bandes, 5 types de filtres,
    de -24 à +24 dB.
  - Bass boost, préampli et balance gauche / droite.
  - Protection contre la saturation.
  - Bouton « Écouter l'original » pour comparer.

  LES PRÉRÉGLAGES
  - 11 préréglages fournis : Électro, Hip-hop, Rock, Films,
    Jeux, Voix et podcasts...
  - Crée les tiens, partage-les dans un petit fichier.
  - Garde tes favoris en haut de la liste.
  - Importe les corrections de casque AutoEq.

  L'APPARENCE
  - Trois styles : Boîte de nuit, Sobre et Studio.
  - Thème clair ou sombre, couleur au choix.
  - Ton propre fond d'écran : image, GIF ou vidéo.
  - Spectre en direct : barres ou vague, avec halo.
  - Curseurs, boutons rotatifs ou courbe à déplacer.

  AU QUOTIDIEN
  - Mini-panneau depuis l'icône près de l'horloge.
  - Raccourcis clavier utilisables partout.
  - Économie d'énergie automatique sur batterie.
  - L'égaliseur fonctionne même quand OxyVibe est fermé.


INSTALLER
------------------------------------------------------------

  1. Télécharge OxyVibe-Installer.exe :
     https://github.com/Luthea/OxyVibe/releases/latest

  2. Lance-le, choisis ta langue et tes sorties audio.

  3. Accepte la demande de Windows.

Le guide complet se trouve dans CONSIGNES.txt.


BON À SAVOIR
------------------------------------------------------------

  - Windows affiche « Éditeur inconnu » : OxyVibe n'est pas
    encore signé, car une signature est payante.

  - Le son envoyé en mode ASIO ou WASAPI exclusif ne passe
    pas par l'égaliseur.

  - Le Bluetooth, le HDMI et les contenus protégés n'ont pas
    encore été testés.


VIE PRIVÉE
------------------------------------------------------------

  - Aucun compte, aucune statistique, aucune publicité.
  - Le son sert seulement à l'égaliseur et au spectre :
    il n'est ni enregistré ni envoyé.
  - Internet sert uniquement à chercher les mises à jour sur
    GitHub. Cette recherche se coupe dans les réglages.


SOUS LE CAPOT
------------------------------------------------------------

OxyVibe est écrit en Rust. L'interface utilise GPUI, la
bibliothèque graphique de l'éditeur Zed.

  oxyvibe/crates/core     calculs du son, préréglages
  oxyvibe/crates/apo      moteur chargé par Windows Audio
  oxyvibe/crates/app      interface
  oxyvibe/crates/setup    installation et désinstallation
  oxyvibe/vendor          copies modifiées de deux parties de GPUI
                          (licence Apache-2.0)
  docs                    site web

Pour fabriquer le programme, voir la fin de CONSIGNES.txt.


LICENCE
------------------------------------------------------------

OxyVibe est un logiciel libre, distribué selon les termes de
la licence publique générale GNU, version 3. Tu peux
l'utiliser, l'étudier, le modifier et le partager. Il est
fourni sans garantie. Texte complet dans le fichier LICENSE.


------------------------------------------------------------
IN ENGLISH

OxyVibe is a free and open source equalizer for Windows 11.
It shapes everything you hear: music, games, movies and
calls. The app is available in French and English, and the
website has an English version: https://luthea.github.io/OxyVibe
