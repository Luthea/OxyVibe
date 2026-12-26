============================================================
  OXYVIBE
  The colorful, fast, and free equalizer for Windows
============================================================

OxyVibe adjusts your PC's sound: bass, mids, treble, and
much more if you want to go the extra mile. It works with everything you
listen to: music, games, movies, and calls.

  Version           0.10.0
  System           Windows 11 (64-bit)
                    Windows 10 22H2: planned, not yet tested
  Languages           French and English
  Price              free
  License           GPL-3.0 (free software)
  Website              https://luthea.github.io/OxyVibe
  Source code       https://github.com/Luthea/OxyVibe


WHAT OXYVIBE DOES
----------------------------------------------- -------------

  SOUND
  - Simple Mode: three settings—bass, midrange, and treble.
  - Advanced Mode: up to 20 bands, 5 filter types,
    from -24 to +24 dB.
  - Bass boost, preamp, and left/right balance.
  - Overdrive protection.
  - “Listen to Original” button for comparison.

  PRESETS
  - 11 presets included: Electro, Hip-hop, Rock, Movies,
    Games, Voice, and Podcasts...
  - Create your own and share them as a file.
  - Keep your favorites at the top of the list.
  - Import AutoEq headphone equalization settings.

  APPEARANCE
  - Three styles: Nightclub, Minimal, and Studio.
  - Light or dark theme; choose your color.
  - Your own wallpaper: image, GIF, or video.
  - Spectrum display
 - Mini-panel accessible from the icon next to the clock.
  - Keyboard shortcuts that work everywhere.
  - Automatic power saving when running on battery.
  - The equalizer works even when OxyVibe is closed.


INSTALL
------------------ ------------------------------------------

  1. Download OxyVibe-Installer.exe:
     https://github.com/Luthea/OxyVibe/releases/latest

  2. Run it, select your language and audio outputs.

  3. Accept the Windows prompt.

The complete guide can be found in INSTRUCTIONS.txt.


GOOD TO KNOW
--------------------------------------------- ---------------

  - Windows displays “Unknown Publisher”: OxyVibe is not
    signed yet, as a digital signature requires a fee.

  - Audio sent in ASIO or exclusive WASAPI mode does not
    pass through the equalizer.

  - Bluetooth, HDMI, and protected content have not
    yet been tested.


PRIVACY
------------------------------------------------------------

  - No accounts, no statistics, no ads.
  - Audio is used only for the equalizer and the spectrum:
    it is neither recorded nor transmitted.
  - The internet is used solely to check for updates on
    GitHub. This check can be disabled in the settings.


UNDER THE HOOD
-------------------------------- ----------------------------

OxyVibe is written in Rust. The interface uses GPUI, the
graphics library from the Zed editor.

  oxyvibe/crates/core     sound calculations, presets
  oxyvibe/crates/apo      engine loaded by Windows Audio
  oxyvibe/crates/app      interface
  oxyvibe/crates/setup    installation and uninstallation
  oxyvibe/vendor          modified copies of two parts of GPUI
                          (Apache-2.0 license)
  docs                    website


LICENSE
-------------------------------------------------------------

OxyVibe is free software, distributed under the terms of
the GNU General Public License, version 3. You may
use, study, modify, and redistribute it. It is
provided “as is.” Full text in the LICENSE file.

------------------------------------------------------------

EN FRANCAIS

OxyVibe est un logiciel libre, distribué selon les termes de
la licence publique générale GNU, version 3. vous pouvez
l'utiliser, l'étudier, le modifier et le repartager. Il est
fourni sans garantie. Texte complet dans le fichier LICENSE.
