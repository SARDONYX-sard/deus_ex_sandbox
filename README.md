# deus_ex_sandbox

An experimental Windows launcher for the Japanese-patched Steam version of Deus Ex.

The original game, Japanese localization patch, and translated game text are not included. Designed exclusively for single-player use.

## Getting Started

1. Launch `deus_ex_sandbox.exe` from a writable directory. To run from source, execute `rtk cargo run --locked` in Git Bash.
2. Open **Settings** in the upper-right corner. Select the game directory containing the `System` subdirectory. Supported file hashes are listed in the [compatibility manifest](docs/compatibility/manifest_deus_ex_steam_ja.json).
3. Select a screen size and click **Play**. Approximately 730 MB of game files will be copied on the first launch. Existing save files are not migrated automatically.
4. During gameplay, press **J** to switch to an over-the-shoulder view or **H** to return to first-person view. The previously selected camera mode is restored after normal conversations.

The game viewport and launcher controls are integrated into a single eframe window. Use the `--play` argument to launch directly into the game without opening the settings screen.

## In-Game Controls

Press **Ctrl + Alt** to release the mouse cursor from the game. Click the game viewport to regain control. Click **Exit** in the top bar to close the game and return to the launcher.

- **Volume:** Adjust or mute the game audio using the default Windows audio output device.
- **High Resolution:** Switch the internal rendering resolution from 720p up to 4K. The game viewport scales to fit the available space while preserving its aspect ratio.
- **FPS Limit:** Click the FPS indicator to select a 30 or 60 FPS cap. Actual frame rates depend on the selected resolution and system performance.
- **Settings:** Adjust the field of view, fonts, and over-the-shoulder camera position. Changes take effect the next time the game is launched.
- **Meiryo Font:** When enabled, full-width Japanese glyphs are rendered at four times their original width and height, then downscaled to fit the original glyph bounds. The final output remains at the game's fixed resolution. Disable this option if Meiryo is not installed on your system.
- **Over-the-Shoulder Aiming:** The camera is aimed at the first intersection point along the firing ray of hitscan weapons. Weapon spread and projectile trajectories remain unchanged. Press **H** to switch to first-person view when aiming near obstacles or using projectile weapons.

## Save Data and Localization

The launcher creates a `dx_data` directory alongside the executable in distributed builds, or at the repository root during development.

Save files are stored in `Save`, and launcher settings are stored in `settings.json`. Generated files are reused on the assumption that the same game installation is being used. Use a separate launcher directory when switching between game versions.

- The launcher supports English and Japanese. Selecting `system` in the language selector follows the Windows language settings. An external `locales/ja.json` file alongside the executable takes precedence over the built-in localization. To add a custom language, select **Create custom.json**, translate only the JSON values, and select the resulting localization file.
- Select **Export Game Text** to generate `dx_data/translation.json`. Existing files will not be overwritten. Edit only the values in the UTF-8 JSON file. Changes are applied the next time the game is launched. Removing a key restores the corresponding original text.
- Use characters representable in CP932 and preserve book markup, line breaks, and menu format specifiers. Not all characters are necessarily supported by the game's fonts.
- Do not redistribute `dx_data` containing modified JSON files or game files.

## Development

```bash
cargo install-bin stage/deus_ex_sandbox --release --locked
```

Copy `test_games.example.json` to `test_games.json` to customize the game paths used by `xtask`.

To run translation integration tests against an actual game installation at the default installation path, use:

```bash
rtk cargo test -p dx_translation -- --include-ignored
```

See also the [design documentation (Japanese)](docs/ja/DESIGN.md).
