# MangoBox Web Admin UI - Design Direction

## Design Read
Self-hosted Telegram Bot API gateway and security console for backend engineers, using an architectural **Nord** colorway (Snow Storm Light / Polar Night Dark) with sharp rectangular geometry (`0px` radii) and crisp 1px hairlines, dial `ENERGY 1 / RHYTHM 2 / MOTION 1`.

## Identity & Color System
- **Visual Language**: Sharp-edged Nordic architectural console (zero rounded corners, sticky viewport navigation rail, subtle tonal surface stepping).
- **Nord Light (Snow Storm)**:
  - Surface `#ECEFF4`, Surface Low `#FFFFFF`, Surface Container `#E5E9F0`, Surface High `#D8DEE9`
  - On-Surface `#2E3440`, On-Surface-Variant `#4C566A`, Outline-Variant `#CBD3E0`
  - Primary Frost `#2B5B84` (`#FFFFFF` text), Primary Container `#DCE8F5` (`#1C3C59` text)
- **Nord Dark (Polar Night)**:
  - Surface `#1E222A`, Surface Low `#252A34`, Surface Container `#2E3440`, Surface High `#3B4252`
  - On-Surface `#ECEFF4`, On-Surface-Variant `#B8C2D4`, Outline-Variant `#3B4252`
  - Primary Frost `#88C0D0` (`#13202A` text), Primary Container `#2C4359` (`#D8EEF5` text)
- **Semantic Aurora Status** (always paired with icon + text):
  - Success: `#1E5629` on `#D8EAD9` (Light) / `#A3BE8C` on `#213D29` (Dark)
  - Warning: `#734A08` on `#F4E5C2` (Light) / `#EBCB8B` on `#403219` (Dark)
  - Error: `#8C232E` on `#F5DADF` (Light) / `#F2A2AA` on `#4D2229` (Dark)

## Geometry & Behavior
- **Corners**: Sharp `0px` (`rounded-none`) across cards, dialogs, buttons, badges, inputs, navigation items, and status bars.
- **Sticky Navigation**: Desktop left rail pinned via `lg:sticky lg:top-0 lg:h-screen lg:overflow-y-auto`.
- **Contrast**: Verified via `contrast-check.py` (all 15 pairings `5.84:1` to `12.49:1`, WCAG AA PASS).
