# xcope_accesskit: the fork's running log

This repository is a fork of AccessKit, carried for an interface toolkit because upstream has repeatedly
shipped adapters that drop parts of the schema the toolkit publishes. The fork tracks upstream `main`; every change
the fork carries is listed here, newest last, with the problem that asked for it and the branch or commit that answers
it. Upstream is offered a change when it is general; the fork does not wait on the answer.

## Divergence from upstream

Forked at upstream `ce8164b` (release `accesskit` 0.25.1, `accesskit_atspi_common` 0.21.0, `accesskit_windows`
0.35.1, `accesskit_macos` 0.27.1, `accesskit_winit` 0.34.1). Nothing carried yet.

## Log

- **2026-09-29.** Fork opened. Surface found missing by the toolkit:
  1. AT-SPI: `keyboard_shortcut` never reaches `Action.GetKeyBinding` (hardcoded empty).
  2. AT-SPI: `EXPANDABLE`, `EXPANDED` and `HAS_POPUP` are never published.
  3. AT-SPI: the Action interface offers only "click"; a disabled clickable node offers no Action interface.
  4. Windows: `keyboard_shortcut` is not mapped to UIA `AcceleratorKey`.
  5. macOS: `keyboard_shortcut` is not exposed.
  6. Android: no attach path for a NativeActivity application (to verify).

  Repairs dispatched for the three AT-SPI gaps (one branch, `fix/atspi-surface`) and the Windows and macOS shortcuts
  (`fix/shortcut-windows-macos`); the Android attach path is unassigned.
