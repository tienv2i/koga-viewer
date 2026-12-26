---
name: photon-chat-ui
description: Design, implement or audit Photon Chat PySide6 settings panels, drawers, popovers and responsive WidgetCard forms.
---

# Photon Chat UI

Read [project rules](../../../AGENTS.md) and the [UI Kit catalog](../../../src/photon_chat/ui_kit/CATALOG.md) before editing.

## WidgetCard

Use **WidgetCard** for a related group of controls in a settings panel, drawer, dialog or popover. Keep the title entirely inside the card. Avoid fieldsets, legends that interrupt the outline, and repeated parent titles.

```text
┌───────────────────────────────────┐
│  Title   Badge             Action │
├───────────────────────────────────┤
│       Label:  [ Value           ] │
│  Long label:  [ Value           ] │
└───────────────────────────────────┘
```

- Draw one continuous rounded outer border. Give the header and body separate padding. Put a single full-width 1 px divider between them, outside both padded areas. Keep the body free of a second frame.
- Left-align the bold title and optional vector icon. Keep optional scope or status badges beside the title and compact actions at the trailing edge. Reserve consistent header height across siblings so adding a badge keeps all dividers aligned.
- Right-align localized labels, including their colons, in a shared column. Align input starts and row baselines. Use an 8–12 px label gap, 8 px row spacing, 10–12 px body padding and 8–12 px between cards at the default scale.
- Measure the available container and translated minimum sizes. For three peer groups, fit three columns, then two with the last card spanning the row, then one. Preserve order, focus and pending edits. Allow vertical scrolling when constrained.
- Check English and Vietnamese, light and dark themes, narrow and wide containers, and enabled and disabled states. Verify uninterrupted outlines, equal divider positions across a row, readable labels and no horizontal clipping.

Reuse `photon_chat.ui_kit.WidgetCard` with `collapsible=False` for fixed groups. Set the title through `title_label`, status through `set_badge()`, actions through `actions_layout` and the form grid through `content_layout`. Reuse the built-in divider. Use theme tokens, 28 px form controls and 10 px card radii. Keep GUI imports within the project's layer rules.

See [ChatPane and RoomModePopover](../../../src/photon_chat/ui/chat_pane.py) for the composer and quick settings. Keep a single Full toolbar, allow its groups to wrap, and open only one popover at a time. Keep related options together. Show search inside the Model card and close the current popover before opening a separate manager. Follow the project screenshot audit and UI Guardian workflow for UI changes.

## Collapsible WidgetCard headers

- WidgetCards that support collapse MUST place the toggle button at the trailing edge of the header.
- Use an upward chevron (`ChevronUp`) while the card body is collapsed.
- Use a right-facing chevron (`ChevronRight`) while the card body is expanded.
- Keep the title and toggle aligned in the same header row, preserve the card divider, and hide only the body when collapsed.
- Reuse the shared `widget_card_collapsible` primitive and a stable state key for every equivalent sidebar card.
