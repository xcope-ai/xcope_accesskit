# xcope_accesskit: the fork's running log

This repository is a fork of AccessKit, carried for an interface toolkit because upstream has repeatedly
shipped adapters that drop parts of the schema the toolkit publishes. The fork tracks upstream `main`; every change
the fork carries is listed here, newest last, with the problem that asked for it and the branch or commit that answers
it. Upstream is offered a change when it is general; the fork does not wait on the answer.

## Divergence from upstream

Rebased onto upstream `432d066`, upstream `main` after the release of `accesskit` 0.25.2, `accesskit_consumer` 0.39.2,
`accesskit_atspi_common` 0.21.1, `accesskit_windows` 0.35.2, `accesskit_macos` 0.27.2 and `accesskit_winit` 0.34.2.
First forked at upstream `ce8164b` (release `accesskit` 0.25.1). On top of upstream the fork carries the repairs logged
below, the Nix flake and Forgejo workflows that stand in for upstream's CI, and this log.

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
- **2026-09-29.** The three AT-SPI gaps repaired on `fix/atspi-surface` and carried on `main` (`b4ad180`, `d52f3b2`,
  `f5fa185`), each with tests that fail without the fix. The key binding follows Chromium: the ARIA text goes to the
  `keyshortcuts` object attribute (which Orca reads first), and the default action's key binding carries GTK's
  `;;<Control>d` accelerator form, checked against Orca 50.2's own parser. The states follow Chromium's `GetAtkState`.
  The Action interface lists actions in Chromium's order, adds `expand`/`collapse` (AT-SPI has no other door to them),
  leaves focus and scroll-into-view to the Component interface, and refuses every action on a disabled node (GTK 3 and
  the Windows adapter), keeping `click` listed. Worth offering upstream as they are. Orca-side findings, not ours to
  fix: `Alt+ArrowDown` is spoken as "<Alt>ArrowDown", and a label ending in `+` is dropped.
- **2026-09-29.** The macOS and Windows shortcuts repaired on `fix/shortcut-windows-macos` and carried on `main`
  (`c3a55c0`, `9beb5c7`). Windows publishes `AcceleratorKey` from `keyboard_shortcut` and `AccessKey` from `access_key`,
  with change events; the accelerator is respelled for Windows readers (`Control` -> `Ctrl`, `Meta` -> `Win`, `Escape`
  -> `Esc`), which departs from Chromium, Firefox and Core-AAM (all pass the ARIA string through) - one function to drop
  if the raw string is preferred. Tests: the translation and the change event ran (Linux, and Wine 11 on a private
  Xvfb); the UIA-client test is compiled, never run on Windows. macOS publishes `AXKeyShortcutsValue` (Core-AAM;
  WebKit's `Meta` -> `Command`, `Alt` -> `Option`) on any element, and `AXMenuItemCmdChar`/`AXMenuItemCmdModifiers` on a
  menu item whose shortcut is Mac modifiers plus one character; compiled for both Apple targets, never run on a Mac.
  Open for a Mac: named keys on menu items, listing custom attributes in `accessibilityAttributeNames`, double
  announcement.
- **2026-09-29.** The Windows shortcut revised (`03aac0b`), by the maintainer's ruling: `AcceleratorKey` carries
  `keyboard_shortcut` verbatim, as Chromium, Firefox and Core-AAM do; the respelling is removed, so a reader meets the
  same string from this adapter as from a browser. The event test (Wine) holds `Control+Shift+T` and `Control+K Meta+K`
  byte-identical and fails with the respelling restored. The Windows mapping now carries no fork-only policy and can be
  offered upstream.
- **2026-09-29.** The toolkit now consumes the fork: every AccessKit crate it uses comes from this repository by
  `git` + `rev` (`ead3f7a`), with one copy of each in its lockfile, and its cargo-deny allows this one git source. Its
  AT-SPI bus arms read the repairs end to end on a private bus: a disabled row reads neither enabled nor sensitive,
  lists `click` and refuses it; a chorded row's binding reads `;;<Control><Shift>C` with `keyshortcuts` verbatim; a
  select reads EXPANDABLE, HAS_POPUP (`listbox`) and `expand`/`collapse` by name, and opens and shuts on them. Put back
  on upstream 0.24.1, each of those readings fails.
- **2026-09-29.** The three AT-SPI repairs closed, confirmed end to end through the toolkit's AT-SPI bus arms. The
  Windows shortcut stays open for a Windows test run, the macOS shortcut for a Mac; the Android attach path is
  unassigned.
- **2026-09-29.** CI moved from upstream's GitHub Actions to Forgejo on Nix (`9063ee9`, `9c78ed4`, `06f9ee4`; the
  branch `ci/nix` also holds the injection pair that verified them). A thin flake pins stable 1.97.1 (with the Windows
  GNU, macOS and iOS-simulator targets) and upstream's MSRV 1.87.0, locked to the toolkit's nixpkgs and rust-overlay;
  `nix run .#ci` runs upstream's checks in 21 stages (formatters, cargo-deny on eight targets, clippy and rustdoc with
  `-D warnings` per matrix row, tests on the MSRV, the Android dex rebuilt and compared). `ci.yml` runs it on the `nix`
  runner on every push and pull request; `windows.yml` cross-builds the four test executables on Linux and runs them on
  the `windows` runner with a proof-of-run step. Verified in CI: a `ci` run failed only at an injected
  clippy warning and a `windows` run only at an injected test, then both ran green. Not carried: macOS
  and iOS tests (no Mac), MSVC, Windows doctests, release-please (every upstream release now conflicts on its deleted
  files; keep the deletion).
- **2026-09-29.** The Windows shortcut closed: its UIA-client test passed on real Windows (Server 2025).
- **2026-10-05.** A member's position in its set, counted from one by both platforms, overflowed at the top of the
  range in both adapters that add the one: AT-SPI's `posinset` was `p + 1` in `usize` (a panic in debug, "0" in
  release, at `usize::MAX`), and the Windows provider's `UIA_PositionInSetPropertyId` converted to `i32` and then added
  (a panic, or a negative position, at exactly `i32::MAX`). AT-SPI now adds in `u128` and spells the position one past
  `usize::MAX`, as the toolkit spells `aria-posinset` (`fe5f4d3`); Windows checks the add as `level` already did
  and publishes no position whose count does not fit an `i32` (`774456e`). Found by the toolkit's table work, which
  fixed the same arithmetic in its own mapping and swept these adapters: no other site adds to a value an application
  states. Each fix's test was watched to fail in CI with the fix taken out (throwaway branch
  `ci/posinset-inject`, deleted after: AT-SPI panicked at the add on Linux, the Windows test panicked at the add
  on the Windows runner) and both pass on the fix.
- **2026-11-20.** Rebased onto upstream `432d066`. None of the repairs above is upstream there, in code or in a release;
  upstream's own threads on them are AccessKit/accesskit#824 and AccessKit/accesskit#867 (issues) and
  AccessKit/accesskit#665 and AccessKit/accesskit#668 (pull requests, neither merged). The only conflicts were
  modify/delete on upstream's three CI files, resolved by keeping the deletion. The commits cited above are the rebased
  ones. On the rebased head `nix run .#ci` is green in all 21 stages; the AT-SPI, Unix, schema and consumer tests pass
  on stable too; the macOS and iOS-simulator adapters check; and under Wine the Windows tests that need no UI Automation
  client pass, the position and `AcceleratorKey` event tests among them, while those that need one stop at Wine's
  `E_NOTIMPL` exactly as they do on upstream's head.
- **2026-12-02.** The toolkit found the adapters dropping three more parts of the schema: no adapter read `invalid`,
  none read `described_by` or `error_message`, and Android's read neither `description` nor `placeholder`. So a text
  field in error told no platform's reader so, and a node described by another was heard nowhere. Repaired on
  `fix/invalid-and-relations`, mapped as the Core Accessibility API Mappings 1.2 map the ARIA attributes, and checked
  against Chromium, Firefox and WebKit and against what Orca and TalkBack read, from their sources:
  - consumer (`4a6931a`, `206e5d5`, `369838f`): a relation naming a node not in the tree is skipped, where
    `controls`, `labelled_by` and the text range's line walk (`previous_on_line`, `next_on_line`) panicked on one;
    `described_by`, `error_message` and their reverses; and the description composed from `described_by` when the
    node has none of its own, as the label always was from `labelled_by`.
  - AT-SPI (`84fef55`): INVALID_ENTRY for any invalid input, DESCRIBED_BY with DESCRIPTION_FOR, ERROR_MESSAGE with
    ERROR_FOR.
  - Windows (`ff97d78`): `IsDataValidForForm` answered on every node, since its documented default is FALSE;
    `DescribedBy`; the error message in `ControllerFor`.
  - macOS (`4087233`): `AXInvalid` ("true", "spelling", "grammar") and `AXErrorMessageElements`.
  - Android (`f762b73`): the hint text (placeholder, then description), content invalid, and the error message's text
    as the error. No words are made up for an invalid node without an error message, so TalkBack, which says nothing
    for content invalid alone, hears an error only where the application names the node holding it.

  Each row was watched to fail with a defect planted: the consumer, AT-SPI and Android rows on Linux, the Windows event
  row under Wine 11, and the macOS rows on an Apple silicon Mac, the first run of this fork's macOS tests anywhere. Not
  repaired here: `details` is unread; no text run carries the `invalid` text attribute; Android raises no
  `CONTENT_CHANGE_TYPE_ERROR` event.
- **2026-12-03.** Android's `InjectingAdapter` panicked on the UI thread when its host view already had an
  accessibility delegate; it now logs a warning, leaves that delegate in place and installs nothing, and a dropped
  adapter removes only the delegate carrying its own handle. Asked for by the toolkit wiring the adapter into a
  NativeActivity's decor view, which nothing there gives a delegate, but a reader must never take an application down.
- **2026-12-24.** Narrator announced nothing when a popup closed and its trigger took the focus back in the same update:
  the Windows adapter raised the trigger's `ExpandCollapseState` first and the focus change last. The focus event now
  goes to the front of the queue. Found by the toolkit listening to a combo box and a date picker; read from Narrator's
  own trace with each order, twice each. The row reads the queue and was watched to fail under Wine 11 with the event
  pushed to the back. Upstream has the same order and has not been told.
- **2026-12-25.** A value in words was published nowhere on Linux: the Value interface carries a number, and the adapter
  read the string only for a label. So a select-only combo box was heard without its answer, "Size, combo box, opens
  popup" before and after another was chosen. It is the object attribute `valuetext` now, on a combo box and on a node
  with a numeric value, where Chromium's `ComputeAttributes` puts it and where Orca 50 looks first
  (`_get_combo_box_value`, `AXValue.get_current_value_text`). Heard with Orca over a window: "Size, combo box, Small".
  No event tells of a change, as Chromium raises none for a select: Orca reads the attribute as the popup hands the
  focus back. An empty string is not published, and a text input's is not either, since that is its text.
- **2026-12-25.** On Linux a list that had only just appeared said `selection-changed`, since each item added already
  selected put its container down for it. Orca 50 answers that by moving to the chosen child of whatever sent it
  (`_on_selection_changed`), so a combo box whose list opened on its first option was heard as "Austria, not selected",
  then as "New Zealand", the one chosen, while Enter took Austria. A container the same update added is passed over now,
  as one it removed already was; an option that joins a list which stood, or is chosen in one, still says so. Heard over
  a window, twice each way, and a select opened on its answer still says it. Chromium raises the event as these adapters
  did, and is heard the same way; Firefox does not. Upstream has not been told.
- **2026-12-29.** Narrator said nothing as a field was refused: the Windows adapter raises `IsDataValidForForm` and
  `FullDescription` as changed, and Narrator speaks neither, so a form refused at Enter was silent until its reader came
  back to the field. Orca says it by itself. The adapter now raises a notification beside the property changes
  (`UiaRaiseNotificationEvent`, as "other" and "all": it neither cuts off what is being said nor is cut off by the
  next), with the text of the error message, or the description where the node names none. It says so as a node is put
  in error and as the reason changes, behind the node's name where the focus is elsewhere; not of a node that comes in
  error, and, where the focus has just come to a node in error, of none but the one it has left, which may have been
  judged again as it was left. The function came with Windows 10 1709 and is looked up, not imported, so that a program
  still starts on an older one. Heard with Narrator (10.0.26100) over a window of this adapter's alone and one of the
  toolkit's: "That is no code" at the Enter, "Phone, edit, Give a number, Invalid" and "Email. It has no domain" by Tab
  from one field in error to the next. Upstream has not been told.
- **2026-12-29.** Narrator said a live region twice, "Nothing was saved, Nothing was saved", where its value is its name
  over again. The toolkit gives a region both, since the macOS adapter says a region by its value and Windows by its
  name; Narrator says the name and then the value. Such a region offers no `ValuePattern` now, unless it is a text
  input. Heard once over the toolkit's window. Upstream has not been told.
