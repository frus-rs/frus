# Milestone 947 — The Windows title bar follows the application

## Objective

The stability audit (T-22) noted that styling the system bars only reached Android. The web
already followed (milestones 749 and 751: the page around the canvas and the browser's toolbar).
This milestone decides the desktop's part and does it where it can be checked.

## The decision

A desktop window has no status bar. Its **title bar** plays that part: the strip of system
chrome above the content. It now answers the same question as a phone's status bar, by the same
rule:

1. a region at the top of the content that states the status bar's icons or colour
   (`AnnotatedRegion` with a `SystemUiOverlayStyle`);
2. otherwise the colour the frame paints there;
3. otherwise the theme's background.

Light icons mean a dark caption. Before this, the caption followed the desktop's own light or
dark mode, so a light application on a dark desktop sat under a black caption, and a dark one
on a light desktop under a white one.

- **Windows:** done here.
- **macOS and Linux:** not changed. winit's only means of doing it there (`Window::set_theme`)
  also changes what `Window::theme` reports, which is where frus reads the desktop's
  brightness from (`MediaQuery::platform_brightness`). An application following the system
  would then read its own caption back as the system's choice. Doing it there needs the
  desktop's brightness read independently, and a Mac to check it on.
- **iOS:** the status bar's style still needs a Mac.

## How, on Windows

- `bar_colors.rs` (new) holds the rule shared with the web: `bar_color`, `page_background`
  (moved from `web_page.rs`), and `caption_is_dark`.
- `App::sync_caption` runs with the other system bars after each frame. It reads the point at
  the top of the content and tells the system only when the answer changes.
- `title_bar::caption_dark` sets `DWMWA_USE_IMMERSIVE_DARK_MODE` directly and does not go
  through winit, so `Window::theme` keeps reporting the desktop's choice.
- **winit puts the desktop's choice back on every `WM_SETTINGCHANGE`**, for any setting, with
  an attribute of its own. A window subclass answers those messages by putting the
  application's choice back after winit has acted, and removes itself on `WM_NCDESTROY`.
- Where the content shares the caption's line (milestone 640), the line is painted in the
  caption's colours, which this now decides. The point read is the first row *under* the line;
  otherwise the line would only ever agree with itself.
- A simulated device keeps the system's caption: the top of its window is the device's own
  status bar.

## Checked

On Windows 11 in dark mode, with the light `notes` example, the caption's pixel was read
through `PrintWindow`:

| | caption | content |
|---|---|---|
| before | `#1e2120` | `#f5f6f8` |
| after | `#f4f1f9` | `#f5f6f8` |
| after, then `WM_SETTINGCHANGE` | `#f4f1f9` | `#f5f6f8` |

The same probe on the old build showed the attribute set by hand going back to dark on
`WM_SETTINGCHANGE`; that is what the subclass is for.

Unit tests cover the rule: the theme alone, a painted top, a stated colour or stated icons
outranking what is painted, and a translucent top read over the background.
