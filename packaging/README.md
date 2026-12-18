# Kaleidoskop @VERSION@

A real-time kaleidoscope for Linux and Android, in four versions:

- **`kaleidoskop`** – the graphical app (GPU). Glass pieces modeled and rendered in Blender tumble with
  rigid-body physics. Two modes:
  - **Mirror tunnel** (default): fly through an endless mirrored space of glowing glass stones, with
    depth of field, light trails and a reaction to whatever music the computer is playing.
  - **Classic**: a realistic kaleidoscope with refraction, depth relief and moving viewpoint.
- **`kaleidoskop-term`** – runs in the terminal, drawn with block characters in 24-bit color.
- **`kaleidoskop.html`** – runs in any web browser, nothing to install.
- **`android/kaleidoskop-v@VERSION@.apk`** – the graphical app for Android phones and tablets.

The on-screen texts are in German.

## Requirements

- Linux on x86-64 with glibc 2.30 or newer (Ubuntu 20.04+, Debian 11+, Fedora, Arch, …).
- Graphical app: a GPU with Vulkan, OpenGL 3.3 or newer drivers (any reasonably current Intel, AMD
  or NVIDIA graphics), on Wayland or X11. Smooth at Full HD on integrated graphics.
- Music reaction: PipeWire or PulseAudio with `parec` (package `pulseaudio-utils` / `pipewire-pulse`).
  Source selectable in the menu: what the computer plays, or the default microphone.
  Without it the app runs normally, just without music.
- Video recording (key R): `ffmpeg` with libx264 (package `ffmpeg`).
- Terminal version: no dependencies (static binary); a terminal with 24-bit color.

## Install

```
tar xzf kaleidoskop-v@VERSION@-linux-x86_64.tar.gz
cd kaleidoskop-v@VERSION@
./install.sh
```

Then start **Kaleidoskop** from the start menu, or run `kaleidoskop` / `kaleidoskop-term`.
Everything also runs straight from the unpacked folder without installing:
`./kaleidoskop`, `./kaleidoskop --fenster` (in a window), `./kaleidoskop-term`.

## Keys (graphical app)

| Key | Action |
|---|---|
| H | menu on/off (all settings live there) |
| T | mirror tunnel / classic |
| Mouse | move: tilt the view · drag or wheel: rotate |
| Space | automatic rotation on/off |
| ← / → | rotate |
| M | next mirror system · E eyepiece · O pieces in oil |
| S / N | shake / refill (both modes) |
| P | party: a few seconds of everything at once (on the phone: shake it) |
| B | equalizer: next of nine styles, after the last one off (also in the menu under "Pegelanzeige") |
| R | record a video with sound (length set in the menu, saved to ~/Videos) |
| + / −, Ctrl + wheel | zoom (hold + / − to zoom continuously) |
| F, Esc | fullscreen on/off |
| Q | quit |

Press **T** to switch between mirror tunnel and classic at any time; your settings are kept.
Menu items that only apply to one mode are greyed out in the other, with a note.
At the bottom of the menu, "Auf Standard zurücksetzen" restores all default settings (after a confirmation).

Menu sections worth exploring: **Raum (3D)** (depth, flight speed, depth of field),
**Musik** (sensitivity, light trails, color theme with presets and color pickers), **Teile**, **Licht**.

**Musik-Effekte** – each one can be switched on/off and tuned with sliders:

- *Equalizer-Steine*: the spectrum is spread across the stones (by size or by color, 8–32 bands),
  each glows and grows with its own frequency band; a live mini spectrum shows the bands.
  Five frequency groups can be switched on/off and weighted individually: Kick & Sub-Bass,
  Bass, Voice & Melody, Snare & Presence, Hi-Hats & Cymbals. Either the stones of switched-off
  groups stay calm, or the chosen groups are spread across all stones.
- *Drehung im Takt*: rotation follows the detected beat. *Musikalisch* (default): strong beats turn
  further than soft ones, hi-hats twitch back, a spring lets the turn overshoot and settle, the
  direction changes every 8/16 beats or on a drop, and the base speed breathes with the loudness.
  Also: gliding (tempo-locked, breathing), ratcheting, swinging. The detected tempo (BPM) is shown under Musik.
- *Drop*: when the music suddenly gets loud after a quiet passage – light flash, pieces whirl apart,
  optionally refill.
- *Spiegel wechseln*: change the mirror system on every drop or every 16/32 beats.
- *Stereo*: left channel lights the left side of the tunnel, right channel the right side
  (playback source only).
- *Flug im Takt*: the tunnel flight speed locks to the tempo (one mirror section per 16/32/64 beats).

- *Lichtblitze*: strength (0 = no flashes) and softness of the flashes on beats and drops.

**Always OLED**: every version draws on a true black background (OLED pixels switch off) with the most
vivid colors; the tunnel is always dark and glowing. **Licht** keeps a slider for the black level.

**Voreinstellungen** – built-in presets (Chillout, Techno, Klassisch, Neon) plus your own: type a name
and press Speichern; ✖ deletes. Presets keep your music source.

**Aufnahme** – record an MP4 with sound (5–300 s). The menu is not in the video.

**Terminal version** – runs in the terminal like Cava, alongside whatever you are doing:
- *Fine raster* (default): sextant blocks, 2 × 3 pixels per character with two fitted colors – three times
  as fine as half blocks. Needs a terminal that draws sextants (Konsole, kitty, WezTerm, foot, recent
  GNOME Terminal); otherwise press F for half blocks.
- *Music*: listens to what is playing (`parec`), pulses with the bass, swings on the beat, and shows an
  equalizer in nine styles that B cycles through (then off): Cava (smooth gradient bars), Hi-Fi LED (fine
  green/red glowing lines), Hi-Fi blue (ice blue with a dot scale, like an 80s hi-fi display), rainbow, mirror (growing up and down from
  a center line), two analog VU meters with needles for left and right, and "VU Neon": two round gauges on dark
  glass with a glowing segment ring, a neon needle with a light trail, peak marker, peak LED and dB readout,
  the bezel pulsing with the beat; both VU styles also come in a small version in the bottom right corner.
  The dot scale and color zones only reach as high as the bars have recently gone. A chosen style always
  stays on screen, resting when there is no sound (B cycles it, A switches between playback, microphone and off).
- *Always OLED*: black background – the light behind the glass drops away and only the colors glow –
  with full color strength and more contrast. The browser version does the same.
- *Afterglow* (G): bright parts fade out softly. *Tunnel* (T): a hinted 3D flight through a tube with
  kaleidoscope walls, in time with the music. *Calm* (R): at most 24 frames/s and gentler reactions.

All keys are shown in its help line (H).

## Android

**Warning: the Android app has not been security-checked.** It is not from the Google Play Store, has not
gone through Google's review or any independent security audit, and was created with substantial help from
an AI. It is offered as it is, without any guarantee. Install it only if you accept that risk.

Copy `android/kaleidoskop-v@VERSION@.apk` to the phone (or download it there from the Releases page) and open
it. Android has to be allowed to install apps from "unknown sources" – separately for the app you open the
APK with: the browser that downloaded it, or the file manager (**Files**, **My Files** or **Eigene Dateien**
on Samsung) if you open it from the Download folder. Google Play Protect may warn about an unknown app.
`INSTALL.md` explains every step, including how to switch the permission off again afterwards.

Requires Android 8 or newer with Vulkan graphics (practically all phones since 2018).
Swipe to rotate. Touching the screen shows a round button at the bottom right; it opens the
settings as an Android-style sheet (from the bottom, in landscape from the right) with switches,
wide sliders and sub-pages. Tap beside the sheet, swipe it down or press Back to close it. The music effects listen to the microphone; the app asks for
permission on first start (Android does not let apps listen to other apps' playback).
Pinch with two fingers to make the picture bigger or smaller. Under **Neigen & Schütteln**:
tilting the device steers (classic: the pieces fall towards the lower edge, tunnel: the view follows;
can be switched off, also right on the menu's first page), and **shaking starts a short party** –
swing, rainbow colors, light trails and its own beat, even without music (duration and sensitivity
adjustable). A quick jolt pushes the stones the other way, like the loose pieces in a real
kaleidoscope (**Rucken**, strength adjustable). While the menu is open the picture holds still.
The APK is signed with Steffen Berg's release key, so later versions install as updates over it.

## Uninstall

```
~/.local/share/kaleidoskop/uninstall.sh          # keeps your settings
~/.local/share/kaleidoskop/uninstall.sh --all    # also removes settings
```

## How this was made

Kaleidoskop was created with substantial help from AI. Steffen Berg came up with the idea and directed the
project – what to build, how it should look and feel, what to change – and tested every version on real
computers and phones. Almost all of the program code, the shaders, the Blender scripts that model and render
the glass pieces, and this documentation were written by Claude, an AI assistant made by Anthropic, in a long
conversation following those directions and feedback. The glass pieces are procedural models rendered in
Blender by those scripts; the program contains no third-party artwork apart from the fonts listed in
`THIRD-PARTY-NOTICES.md`.

## License

Kaleidoskop is open source under the MIT License; see `LICENSE.txt`. The source code is at
https://github.com/Home-Route1/Kaleidoskop-Source. Kaleidoskop is built on open-source components whose licenses and notices are collected in
`THIRD-PARTY-NOTICES.md`.
