# Larper: what it adds over CNF-Larp

Compared with [CNF-Larp](https://git.gtahub.st/recklessfish/CNF-Larp) at commit `345fcde` (2026-12-06).

- **Our own** means it was made for Larper and was not found in the other fork sources compared.
- Any other name is the fork or person it came from.
- Larper is now built on [DelusionFix](https://github.com/DelusionalWizard/DelusionFix) 1.7.2, which gathers work from many forks.

## Using these ideas

I'd love for people to implement my own ideas and features (the ones marked **our own**) in their projects. I'd appreciate credit: **khokiwd** (Larper).

## Menus and interface

- Larper Settings menu on F1 with new tabs, layout, black and grey theme and sharp corners: **our own**, first modelled on [Darner](https://git.gtahub.st/TrustNo1/Darner)'s F1 menu
- Pricedown title font with a lighter text font: **our own** (Pricedown is by Typodermic)
- Draggable and resizable F1 and F3 windows with smooth scrolling and resizing: **our own**
- Menus drawn off the game's frame thread, so opening them costs less performance: **our own**
- F3 performance panel: **Darner**, recoloured by us
- Preload screen in the menu's style, with a red Play Now button: **our own**
- Graphics presets (PS5, PS5 Pro, Xbox Series X and S, Crysis) with an Apply button: **our own**
- Save And Restart, console labels on graphics choices and orange mod-conflict warnings: **our own**

## Display

- HDR10 output: **Darner** (also sov87), merged with **DelusionFix**'s HDR fixes
- Frame rate cap options: **Darner** and **DelusionFix**; the fix for the 30 fps lock is **our own**
- Aspect ratio and ultrawide: **Darner**
- Borderless fullscreen setting: **Darner**
- DLAA in the menu: **Darner**

## Upscaling and frame generation

- Skodar frame generation: **Skodar**, via **DelusionFix**
- Motion-vector frame generation: via **DelusionFix**
- DLSS Ray Reconstruction: **DropItLikeItsHot** (RicerBoy), via **DelusionFix**
- Frame pacing fixes, Even Frame Starts and a Reflex limiter: **gamingwithhomie**, **Zelbrad** (VIda-LARP) and **larp-frontier**, via **DelusionFix**

## Post-FX toggles

- Depth of field, with an option to keep it in photo mode only: **our own**
- Bloom: **our own**
- Chromatic aberration: **our own**
- Heat haze: **our own**, combined with **Darner**'s haze scattering switch
- Vignette, dark screen edges and screen overlay: **Darner**
- Aim and speed vignette, and lens flare: idea from **Darner**, patched **our own** way
- Switching without a restart where possible: **our own**

## Camera and controls

- First-person view and field of view slider: **worldsmith** by worldsmithh
- Touchpad / View button cycle into first person: **our own**
- Full aim-down-sights in first person: **our own**
- Kiroshi Optics Zoom: **our own** (idea from Cyberpunk 2077)
- Mouse smoothing and a mouse sensitivity slider: **our own**
- Raw mouse input switch: **our own** menu option
- Key bindings page: **Darner**'s bindings file, with **our own** in-menu editor
- On-screen button prompts (Xbox, PlayStation, keyboard): **Darner**
- Native DualSense, DualShock 4, Stadia and generic pads, with adaptive triggers, light bar and rumble: **Darner**
- DualSense touchpad fix: **our own**

## Mod installers

- ReShade (add-on support) installer in the menu: **our own** (ReShade is by crosire)
- "Anti Piss Filter" preset download: **our own**
- DLSS 5 setup from files you provide: **our own**

## Performance, stutter and memory

- Driver shader-cache fill, load line in the log and `LARP_STREAM_FOLLOW`: **larp-winner**
- `LARP_PIPELINE_CACHE_DIR`: **LarpCity** (`larp-main`)
- 8 GB card optimisations and long-session stutter fixes: **DelusionFix**
- Memory watch: **larp-dilih**, via DelusionFix
- Residency priorities and lock-free memory checks: **Thanos-Larp**, via DelusionFix
- Faster texture unpacking (AVX2): **Texbirds** (Foxhound), via DelusionFix
- Driver-cache trimming: **RicerBoy**, via DelusionFix
- Cancelled uploads for freed geometry: **Bad3r**, via DelusionFix
- Spare texture heaps: **Bruno Magalhães**, via DelusionFix
- Offline shader precompile: via **DelusionFix**

## Graphics and game fixes

- Shadow, lighting and water shader fixes: **larpcity** pull requests, **Bellic**, **affluentlizard** and **larp-dan**, via DelusionFix
- Weather no longer getting stuck: **sov87** (larp-weather-fix), via DelusionFix
- Crash and stability guards: **larpcity** contributors (AntoanBG3, egemego, amazedturnip, dot-mike), via **larp-dilih** and DelusionFix
- Long-session audio fixes, gain and reverb controls: **gamingwithhomie**, **fuzeofficial** and **RicerBoy**, via DelusionFix
- Intro skip that keeps later movies: via **DelusionFix**
- Record-set and GPU wait guards: **MackarelGhost**, via larp-dan and DelusionFix

## Tools

- `mods\` folder loader and `zip-logs`: **LarpCity**, via DelusionFix

## Base credits

- **VIctory** by Marvisak and contributors is the base of CNF-Larp and everything above.
- **XCL** by ivall was used as a reference.
- **CNF-Larp** by CNF is the starting point of this comparison.
