# MangoBox Web Admin UI — Design Direction

## Design Read
Reading this as: Self-hosted Telegram Bot API gateway and operations console for backend engineers and infrastructure operators, in a Google Material Design 3 tonal surface language, dial `ENERGY 1 / RHYTHM 2 / MOTION 1`.

## Identity & Color System
- **Visual Language**: Material Design 3 (M3) tonal elevation system.
- **Core Palette** (1 primary accent + neutral tonal surfaces, supporting both Light and Dark themes):
  - **Primary Accent**: Material Blue (`#0B57D0` Light / `#A8C7FA` Dark) with Primary Container (`#D3E3FD` / `#0842A0`).
  - **Neutral Tonal Surfaces**:
    - Light: Surface `#F8F9FC`, Container Low `#FFFFFF`, Container `#F0F4F9`, Container High `#E9EEF6`, On-Surface `#1F1F1F`, On-Surface-Variant `#444746`, Outline-Variant `#C4C7C5`.
    - Dark: Surface `#111318`, Container Low `#191C22`, Container `#1F2229`, Container High `#282B33`, On-Surface `#E3E2E6`, On-Surface-Variant `#C4C6D0`, Outline-Variant `#44474F`.
  - **Semantic Status** (paired with icon and text, never color alone):
    - Success (`#146C2E` on `#C4EED0` Light / `#6DD58C` on `#0F5223` Dark)
    - Warning (`#854D0E` on `#FEF08A` Light / `#FDE047` on `#422006` Dark)
    - Error (`#B3261E` on `#F9DEDC` Light / `#F2B8B5` on `#8C1D18` Dark)

## Dials & Decisions
- **ENERGY 1 (Calm)**: High-clarity operational console; no neon glows, no rainbow accents, no background grids.
- **RHYTHM 2 (Varied with structure)**: Dashboard leads with one primary Live Telemetry & Throughput focal panel, followed by secondary gateway details and reference links rather than uniform copy-paste stat grids.
- **MOTION 1 (Hover & state transitions only)**: Subtle 150ms state transitions; no pulsing status dots or looping animations; respects `prefers-reduced-motion`.
- **Typography**: System sans-serif stack for readability; monospace strictly for tokens, chat IDs, URLs, timestamps, and code snippets.
- **Radii**: M3 scale — `24px` dialogs, `16px` surface cards, `12px` nav items/secondary buttons, `8px` inputs, `full` primary CTAs & M3 active indicators.
