# Clint Brand Assets

Visual identity for **Clint** (*Clips Lined-up In No Time*): a 6-chamber film reel paired with a condensed cinema wordmark featuring a clean diagonal cut through the `I`.

## Palette

| Role | Hex | Usage |
|---|---|---|
| Obsidian | `#121317` | Dark surfaces, primary banner background |
| Alabaster | `#F5F1E8` | Wordmark on dark surfaces |
| Light Surface | `#F5F2EB` | Inverted light banner background |
| Deep Ink | `#16171C` | Inverted wordmark and reel on light surfaces |
| Champagne Brass | `#B8A382` | Flat reel mark on dark surfaces |
| Live Chamber | `#EC6733` / `#DC481B` | Single accent dot inside the active right chamber (dark / light) |

## Logos (`assets/logo/`)

| File | Description |
|---|---|
| [clint.png](logo/clint.png), [clint-1024.png](logo/clint-1024.png), [clint.svg](logo/clint.svg) | Primary squircle app icon (transparent outside squircle) |
| [banner.svg](logo/banner.svg), [banner.png](logo/banner.png) | Dark banner (`1280×640`) |
| [banner-light.svg](logo/banner-light.svg), [banner-light.png](logo/banner-light.png) | Inverted light banner (`1280×640`) |
| [lockup-dark.svg](logo/lockup-dark.svg), [lockup-dark.png](logo/lockup-dark.png) | Transparent horizontal lockup for dark backgrounds |
| [lockup-light.svg](logo/lockup-light.svg), [lockup-light.png](logo/lockup-light.png) | Transparent inverted horizontal lockup for light backgrounds |
| [lockup-mono-white.svg](logo/lockup-mono-white.svg), [lockup-mono-white.png](logo/lockup-mono-white.png) | Transparent 1-color white lockup |
| [lockup-mono-black.svg](logo/lockup-mono-black.svg), [lockup-mono-black.png](logo/lockup-mono-black.png) | Transparent 1-color black lockup |
| [mark-dark.svg](logo/mark-dark.svg), [mark-dark.png](logo/mark-dark.png) | Transparent standalone reel mark for dark backgrounds |
| [mark-light.svg](logo/mark-light.svg), [mark-light.png](logo/mark-light.png) | Transparent inverted standalone reel mark for light backgrounds |
| [mark-mono-white.svg](logo/mark-mono-white.svg), [mark-mono-white.png](logo/mark-mono-white.png) | Transparent 1-color white reel mark |
| [mark-mono-black.svg](logo/mark-mono-black.svg), [mark-mono-black.png](logo/mark-mono-black.png) | Transparent 1-color black reel mark |
| [wordmark-dark.svg](logo/wordmark-dark.svg), [wordmark-dark.png](logo/wordmark-dark.png) | Transparent `CLINT` wordmark for dark backgrounds |
| [wordmark-light.svg](logo/wordmark-light.svg), [wordmark-light.png](logo/wordmark-light.png) | Transparent inverted `CLINT` wordmark for light backgrounds |

## Start screen (`assets/start/`)

| File | Description |
|---|---|
| [sunset-dark.webp](start/sunset-dark.webp), [sunset-dark.svg](start/sunset-dark.svg) | Background of an empty film in the dark theme (`1920×1080`): the reel sets as the sun behind mesas |
| [sunset-light.webp](start/sunset-light.webp), [sunset-light.svg](start/sunset-light.svg) | The same by day, for the light theme |

The app loads the `.webp`; after changing an `.svg`, render it again: `rsvg-convert sunset-dark.svg | magick - -strip -quality 90 sunset-dark.webp`.

## App Icons & Favicons (`assets/icons/`)

| File | Target |
|---|---|
| [clint.ico](icons/clint.ico) | Windows application & taskbar icon (`16`–`256` px); embedded by `crates/app/build.rs` |
| [clint.desktop](icons/clint.desktop) | FreeDesktop Linux launcher entry (`StartupWMClass=clint`, `Icon=clint`) |
| `icons/hicolor/{16x16..512x512}/apps/clint.png` & [scalable](icons/hicolor/scalable/apps/clint.svg) | FreeDesktop Linux hicolor icon theme |
| [favicon.ico](icons/favicon.ico), [favicon.svg](icons/favicon.svg), [favicon-16x16.png](icons/favicon-16x16.png), [favicon-32x32.png](icons/favicon-32x32.png) | Web favicons |
| [apple-touch-icon.png](icons/apple-touch-icon.png), [icon-192.png](icons/icon-192.png), [icon-512.png](icons/icon-512.png) | iOS touch icon & PWA manifest icons |
