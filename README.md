# Larper

A compatibility layer for running an Xbox Series title on Windows from files you supply, with its own settings menu, effect toggles and camera options.

**This repository contains no game files or assets.** You need your own copy of the game. It is not affiliated with or endorsed by the game's developer or publisher.

- [What Larper adds, with credits](LARPER-FEATURES.md)
- Larper is a modified version of [DelusionFix](https://github.com/DelusionalWizard/DelusionFix); its own guide is [README-DelusionFix.md](README-DelusionFix.md).

## Using these ideas

I'd love for people to implement my own ideas and features in their projects, but I'd appreciate credit: **khokiwd** (Larper). The [feature list](LARPER-FEATURES.md) says which ones they are. Everything credited there to someone else is theirs.

## Building

Needs Windows 10/11 x64, Rust, a C++17 compiler and `dxc`.

```powershell
cd larp-src
cargo build --release -p larp
```

The menu's title font (Pricedown) is not included. To use it, put your own licensed `PricedownBl.otf` in `larp-src/crates/larp-gpu/assets/` before building; without it the menu uses a Windows font.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
