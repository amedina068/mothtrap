# Mothtrap Design System

The Mothtrap dashboard is a tool for developers who read errors under pressure. It must show the facts of an error fast: what failed, where, how often, and since when.

The dashboard uses React 19, `@inertiajs/react`, Tailwind CSS 4 and shadcn/ui (new-york style) on Radix. The icons come from `lucide-react`. The design direction is Refactoring UI: hierarchy from weight and color, tinted grays, generous spacing, soft layered shadows, few borders and one accent.

The tokens are in `resources/css/app.css`. If this file and `app.css` disagree on a value, `app.css` is correct.

## Voice

Short, exact and technical. A label names the thing or the action: "Copy the DSN", "Resolve", "Send a test event". A description gives the fact and the next step.

- Show numbers, times and states. Do not hide them behind adjectives.
- An error message says what happened, then what to do.
- No mascots, no jokes, no celebration text. "First event received" is enough.
- Do not add an "AI" label unless the feature uses AI.

## Color

The tokens are CSS variables in OKLCH on `:root` (light) and `.dark` (dark). Tailwind reads them through `@theme inline`. Use the Tailwind names, for example `bg-card`, `text-muted-foreground` and `ring-edge`. Do not write a raw color in a component.

### Scales

| Scale | Values | Use |
|-------|--------|-----|
| `--gray-50` to `--gray-950` | Hue 260 (cool slate), chroma 0.002 to 0.024 | The source of the neutral tokens. Components do not use the scale directly. |
| `--accent-600`, `--accent-300` | Violet, hue 288 | The one accent: `--primary` and `--ring`. 600 is for light, 300 is for dark. |

Add a step to a scale only when a token needs it.

### Semantic tokens

| Token | Light | Dark | Role |
|-------|-------|------|------|
| `--background` | white | `oklch(0.17 0.012 260)` | Page background |
| `--card`, `--popover` | white | L 0.205 and 0.225, hue 260 | Raised surfaces. In dark mode, a raised surface is lighter than the page. |
| `--muted`, `--secondary`, `--accent` | `--gray-100` | L 0.24 to 0.26, hue 260 | Wells, code backgrounds, hover backgrounds |
| `--primary` | `--accent-600` | `--accent-300` | Primary button, links, selected items |
| `--destructive` | red, hue 27 | light red | Destructive actions, errors |
| `--success`, `--warning`, `--info` | green, amber, blue | lighter tints | States and levels |
| `--border` | `--gray-900` at 10 percent | white at 10 percent | Dividers and table rows |
| `--input` | `--gray-900` at 18 percent | white at 15 percent | The edge of fields and outline buttons |
| `--edge` | `--gray-900` at 6 percent | white at 8 percent | The ring around cards, menus and dialogs |
| `--overlay` | `--gray-950` at 40 percent | black at 60 percent | The backdrop of a dialog or a sheet |
| `--ring` | `--accent-600` | `--accent-300` | The focus ring |
| `--sidebar-*` | `--gray-50` surface | darker than the page | The sidebar |

Each state color is one token for the text and for the fill. A soft badge uses the token as text on the same token at 10 percent: `bg-success/10 text-success`. The classes are the same in light and dark, because the token changes with the theme.

### Text colors

Use three text colors. Hierarchy comes from weight and color, not from size.

| Role | Class | Use |
|------|-------|-----|
| Strong | `text-foreground` | Headings, values, titles, input text |
| Default | `text-body` | Paragraphs, table cells |
| Muted | `text-muted-foreground` | Labels, descriptions, hints, table headings, timestamps |

De-emphasize the label and emphasize the value. Do not use a lighter gray than `text-muted-foreground` for text. Do not use opacity on a text color.

### Contrast

`node scripts/check-contrast.mjs` measures each pair below in both themes. It exits with an error when a text pair is below 4.5:1 (WCAG AA) or the ring is below 3:1. After a token change, run `node scripts/check-contrast.mjs --markdown` and paste the new table here.

| Foreground | Background | Minimum | Light | Dark |
|---|---|---|---|---|
| `--foreground` | `--background` | 4.5:1 | 17.72:1 | 18.31:1 |
| `--foreground` | `--muted` | 4.5:1 | 16.11:1 | 15.76:1 |
| `--card-foreground` | `--card` | 4.5:1 | 17.72:1 | 17.16:1 |
| `--popover-foreground` | `--popover` | 4.5:1 | 17.72:1 | 16.38:1 |
| `--body` | `--background` | 4.5:1 | 10.43:1 | 12.91:1 |
| `--body` | `--card` | 4.5:1 | 10.43:1 | 12.09:1 |
| `--muted-foreground` | `--background` | 4.5:1 | 5.51:1 | 7.43:1 |
| `--muted-foreground` | `--card` | 4.5:1 | 5.51:1 | 6.96:1 |
| `--muted-foreground` | `--muted` | 4.5:1 | 5.00:1 | 6.39:1 |
| `--muted-foreground` | `--sidebar` | 4.5:1 | 5.27:1 | 7.65:1 |
| `--muted-foreground` | `--sidebar-accent` | 4.5:1 | 4.69:1 | 6.39:1 |
| `--primary` | `--background` | 4.5:1 | 6.01:1 | 8.26:1 |
| `--primary-foreground` | `--primary` | 4.5:1 | 6.01:1 | 8.50:1 |
| `--secondary-foreground` | `--secondary` | 4.5:1 | 16.11:1 | 14.88:1 |
| `--accent-foreground` | `--accent` | 4.5:1 | 16.11:1 | 14.88:1 |
| `--sidebar-foreground` | `--sidebar` | 4.5:1 | 9.99:1 | 13.28:1 |
| `--sidebar-accent-foreground` | `--sidebar-accent` | 4.5:1 | 15.09:1 | 15.76:1 |
| `--sidebar-primary-foreground` | `--sidebar-primary` | 4.5:1 | 6.01:1 | 8.50:1 |
| `--destructive-foreground` | `--destructive` | 4.5:1 | 5.82:1 | 7.43:1 |
| `--destructive` | `--background` | 4.5:1 | 5.82:1 | 7.22:1 |
| `--destructive` | `--destructive/10` | 4.5:1 | 4.96:1 | 6.38:1 |
| `--success` | `--background` | 4.5:1 | 5.66:1 | 9.43:1 |
| `--success` | `--success/10` | 4.5:1 | 4.91:1 | 8.06:1 |
| `--warning` | `--background` | 4.5:1 | 5.45:1 | 10.81:1 |
| `--warning` | `--warning/10` | 4.5:1 | 4.75:1 | 9.13:1 |
| `--info` | `--background` | 4.5:1 | 5.82:1 | 8.64:1 |
| `--info` | `--info/10` | 4.5:1 | 5.04:1 | 7.44:1 |
| `--ring` | `--background` | 3:1 | 6.01:1 | 8.26:1 |
| `--ring` | `--card` | 3:1 | 6.01:1 | 7.74:1 |
| `--ring` | `--sidebar` | 3:1 | 5.75:1 | 8.50:1 |
| `--ring` | `--popover` | 3:1 | 6.01:1 | 7.39:1 |

### Issue levels

Each level has a word, an icon and a color. Color is never the only signal.

| Level | Badge variant | Icon | Classes (light and dark) |
|-------|---------------|------|--------------------------|
| `fatal` (also the level `critical`) | `destructive-solid` | `OctagonX` | `bg-destructive text-destructive-foreground` |
| `error` | `destructive` | `CircleX` | `bg-destructive/10 text-destructive` |
| `warning` | `warning` | `TriangleAlert` | `bg-warning/10 text-warning` |
| `info` | `info` | `Info` | `bg-info/10 text-info` |
| `debug` | `secondary` | `Bug` | `bg-secondary text-muted-foreground` |

### Issue states

| State | Badge variant | Icon | Classes (light and dark) |
|-------|---------------|------|--------------------------|
| Unresolved | `outline` | `CircleDot` | `inset-ring-input text-foreground` |
| Resolved | `success` | `CircleCheck` | `bg-success/10 text-success` |
| Muted | `secondary` | `BellOff` | `bg-secondary text-muted-foreground` |
| Regression | `default` with classes | `RotateCcw` | `bg-foreground text-background`, with the word "Regression" |

"Regression" is the one inverted badge. A person must see at once that an error came back, so no level and no other state has this style. The badge is before the level. After it, the text says in which release and when the error came back (`components/issues/Regression.tsx`). The release is the one of the event that opened the issue again, not the last release of the issue.

## Typography

| Family | Source | Use |
|--------|--------|-----|
| Instrument Sans 400, 500, 600 | `bunny()` in `vite.config.ts`, added by `{{ fonts() }}` in `resources/views/app.html` | Headings, body text, labels, buttons |
| The system monospace font | Tailwind `font-mono` | Everything a person copies or compares |

- Use `font-mono` for ids, event ids, fingerprints, DSNs, tokens, URLs, times, releases, file paths and stack frames.
- Use `tabular-nums` for counts and other numbers that change.
- Headings use weight 600. Labels and buttons use 500. Body text uses 400. Do not use `font-bold`.
- The page title (h1) is `text-xl font-semibold`. A section title is `text-base font-semibold`.
- Body text is `text-base` on phones and `sm:text-sm` from 640 px. Fields obey the same rule, so iOS does not zoom.
- Code text is `text-[0.8125rem]` (13 px).

## Spacing and layout

The spacing scale is the Tailwind 4 px scale. Use these named gaps.

| Gap | Class | Use |
|-----|-------|-----|
| Page | `px-4 py-8 sm:px-6 lg:px-8` | The main content area |
| Section | `gap-8` (32 px) | Between the sections of a page |
| Field | `gap-6` (24 px) | Between the fields of a form |
| Label | `gap-2` (8 px) | Between a label, its field and its error |

- The `main` element of `AppLayout` is the one content container. A page adds no side padding and does not center itself, so the content starts at the same x position on every page.
- A form or a guide has a maximum width of `max-w-2xl`. A list page uses the full width.
- Labels are a last resort. If the first option of a filter names the filter ("All levels"), the label is `sr-only`. If each row of a list repeats the same control, the label of that control is `sr-only`.
- A table row is 48 px (`h-12`). The table heading row is 40 px. The UI has one density. A row of the issue list has the title and one line with the short id, the state, the level and the place, so it is about 60 px on a wide screen. The row of a regression has one line more.
- Put a table directly on the page background, not in a card.

## Shape and depth

| Radius | Value | Use |
|--------|-------|-----|
| `rounded-sm` | 6 px | Checkboxes, small marks |
| `rounded-md` | 8 px | Buttons, fields, badges, menu items |
| `rounded-lg` | 10 px | Menus, select lists, popovers, toasts |
| `rounded-xl` | 14 px | Cards, dialogs |

If a rounded element is inside another rounded element, make the inner radius equal to the outer radius minus the padding.

| Shadow | Use |
|--------|-----|
| `shadow-xs` | Buttons, fields |
| `shadow-sm` | Cards |
| `shadow-md` | Popovers, tooltips |
| `shadow-lg` | Menus, select lists, dialogs, toasts |

- The shadows are soft, have two layers, and have the gray hue. The dark theme has no shadows (each `--elevation-*` is empty).
- Pair a shadow with `ring-1 ring-edge`, never with a solid border.
- Use borders only for table rows and dividers (`border-border`). Fields use `inset-ring-input`.
- Separate content with white space first, then a background tint, then a divider, then a card. Use a card only for a standalone item or a clickable item.
- Do not put a card on a raised surface. The main panel of the shell is raised, so the sections of a detail page have no card. A section is a heading and its content, with `gap-10` between sections.
- To group a small set of values, for example the facts of an issue, use one `bg-muted/60` panel with no border, not one card for each value.

## Icons

Use named imports from `lucide-react`, for example `import { Copy } from 'lucide-react'`. The size is `size-4` next to `text-sm`. Add `shrink-0` in a flex row. Do not add a second icon library.

## Dark mode

`resources/js/lib/theme.ts` reads the `appearance` value (`light`, `dark` or `system`) from `localStorage` and toggles the `dark` class on `<html>`. The `appearance` cookie lets the server render the correct class before the scripts load. Each token has a dark value. Components use a `dark:` class only for a surface that a token does not cover, for example `dark:bg-foreground/5` on fields and outline buttons.

## Components

The base components are the shadcn files in `resources/js/components/ui`. Mothtrap restyled these files:

| Component | Rules |
|-----------|-------|
| `Button` | Variants: `default` (primary), `secondary`, `outline`, `ghost`, `destructive`, `link`. Use the sizes `default` (40 px) and `sm` (32 px). `sm`, `xs` and the icon sizes grow to 40 px on touch screens. `loading` disables the button, sets `aria-busy` and shows a spinner. With `asChild`, `loading` cannot disable a link and shows no spinner. Do not use `loading` with `asChild`. |
| `Input`, `Textarea`, `Select`, `NativeSelect` | 40 px tall, `inset-ring-input`, an inset focus ring. `aria-invalid` makes the edge red. |
| `Card` | `bg-card`, `shadow-sm`, `ring-1 ring-edge`, `rounded-xl`, no border. |
| `Badge` | Variants: `default`, `secondary`, `outline`, `destructive`, `destructive-solid`, `success`, `warning`, `info`. A soft badge (`destructive`, `success`, `warning`, `info`) gets `inset-ring-0`, because the tint is the edge. A tag or a chip, for example a channel name or a key scope, uses `secondary` with `text-foreground`, not `outline`. |
| `Table` | Muted headings, `text-body` cells, 48 px rows. Only a row with a link gets a hover background. If the row has one main link, a click on the row opens that link (`rowLink` in `lib/row-link.ts`): the text stays selectable, and the middle button opens a new tab. `TableEmpty` is one full-width row for an empty table. |
| `Dialog`, `DropdownMenu`, `Select` list | `bg-popover`, `shadow-lg`, `ring-1 ring-edge`. Menu items grow to 40 px on touch screens. |
| `Tabs` | Muted triggers and a strong active trigger. The `line` variant underlines the active trigger in `--primary`. |
| `Sidebar` | The active item changes its background and color, never its weight. Items grow to 40 px on touch screens. |
| `Toaster` | One instance in `app.tsx`. The icon has the state color. |

- Use one primary button in each view. A dialog is a separate view.
- A destructive action uses `outline` or `ghost`. Use the `destructive` variant only in the confirm dialog.
- Do not change a file in `components/ui` for one page. The folder is frozen.

The shared components and hooks are `useMutation`, `EmptyState`, `ErrorState`, `ConfirmDialog`, `Banner`, `CopyButton`, `PageSkeleton`, `Time`, `Pagination`, `StatusBadge`, `LevelBadge`, `Sparkline`, `TagSummary` and `IssueSummary`. `IssueSummary` is the issue cell of each table of issues, so an issue looks the same in all of them. Each DSN, token, key, command and snippet has a `CopyButton`. A snippet with a placeholder in place of a value does not work, so it has the button that makes the value, not a `CopyButton`.

### Advanced settings

A setting that most teams never change goes in `components/common/Advanced.tsx`, a closed native `<details>`. Its summary line gives the present values, so a closed part hides no setting that is on. The part opens when a field in it has an error, or when the URL has the id of a field in it.

## Accessibility

- The focus ring is the `focus-ring` utility (2 px of `--ring`, 2 px offset). Fields use `focus-ring-inset`. Do not remove a focus ring without a replacement.
- Text has 4.5:1 contrast and the ring has 3:1, in both themes. The contrast script proves it.
- Each page has one `h1` and the landmarks `header`, `nav` and `main`. After a navigation, focus goes to the `h1`. If the link names a section (`#id`) in `main`, focus goes to that section.
- "Skip to main content" is the first Tab stop of the shell. It moves the focus to `main`.
- The breadcrumbs are a `nav` with the label "Breadcrumb". The last item is the current page. Below 640 px, a header with page controls shows only the last item, so a long path does not cut the name of the page.
- One polite live region announces toasts, poll changes and the "Paused" state.
- Every action works with the keyboard. Each input has a label. A field error connects to its input with `aria-describedby` and sets `aria-invalid`.
- axe is clean in the smoke test (wcag2a, wcag2aa, wcag21aa, best-practice).

## Keyboard shortcuts

`hooks/use-hotkeys.ts` ignores keys while an input, a dialog or a menu has focus. Each shortcut also has a visible button. Touch screens do not need the shortcuts.

| Key | Page | Action |
|-----|------|--------|
| `j` | Issues list | Move to the next issue |
| `k` | Issues list | Move to the previous issue |
| `e` | Issues list | Resolve the current issue, with Undo |
| `e` | Issue page | Resolve the issue, with Undo |
| `m` | Issue page | Mute the issue until it gets worse, with Undo |
| `a` | Issue page | Open the "Assign" menu |
| `j` | Issue page | Go to the next issue of the last list. At its end, a message says so |
| `k` | Issue page | Go to the previous issue of the last list. At its start, a message says so |
| `?` | Issues list, issue page | Open the help dialog with every shortcut |

## States

Each page task lists the states that apply to its page.

| State | Template |
|-------|----------|
| Loading | A skeleton with the shape of the content. A deferred prop shows a skeleton in its section only. |
| Empty, first run | `EmptyState` with one sentence and the command or the snippet that fills it |
| Empty, no results | `EmptyState` with "Clear the filters" |
| Empty, a section of a page with other data | One line of text in `text-muted-foreground sm:text-sm`, not a box |
| Empty, permission | `EmptyState` that says who can do the action |
| Error | `ErrorState` that says what happened, with a Retry button. The `rescue` content of a deferred prop shows after a server error and also after a network failure (`lib/deferred-failures.ts`). |
| Offline or paused | The live pill says "Paused" and has a retry button |
| Partial | The loaded sections show. A deferred section shows its skeleton. |
| Read-only | The actions do not show. A short note gives the reason. |

An empty state has a `bg-muted/60` background, no border and no illustration.

## Feedback

| Kind | When |
|------|------|
| Toast | The result of an action that the user started. An issue state change adds Undo. |
| Inline | A field error under its field. A form error above the submit button. |
| Banner | A condition of the whole page or the system, for example mail delivery that only writes a log |
| Confirm dialog | Before a destructive action. It names the object and the result. Focus starts on Cancel. |

A button in flight is disabled and shows a spinner. Undo exists only for issue state changes.

## Motion

- Animate opacity and position for 150 to 200 ms. A color transition on hover or focus is 150 ms or less.
- When `prefers-reduced-motion: reduce` is on, `app.css` sets every animation and transition to 0.01 ms. A live dot also uses `motion-reduce:animate-none`.
- No bounce, spring or confetti.

## Responsive

| Width | Layout |
|-------|--------|
| 360 px | One column. Below 768 px, the sidebar is a sheet. Tables scroll in their container. |
| 768 px | A form can have two columns. The sidebar is a column that can collapse to its icons. |
| 1280 px | The sidebar is open. Lists use the full width. |

- A page has no horizontal scroll at 360, 768 and 1280 px. Code blocks and tables are the only exceptions.
- Touch targets are 40 px or more.
- On a phone, the information comes before the controls. The sort of the issue list is in the sheet of the filters. The issue page keeps Resolve and Mute, and one "More actions" menu has the other actions.

## Copy

- Use sentence case. Do not use an em dash.
- A button label is a verb and an object: "Send a test event", not "Submit".
- An error says what happened, then what to do: "The URL did not answer. Check the URL, then try again."
- Do not show system words in the UI: no class names, no SQL and no stack traces.
- Use `example.com` data in docs and screenshots.

## Time and number formats

- `Time` shows a `<time datetime>` element. Lists show the relative time ("4m ago"). The tooltip shows the UTC time ("2026-12-12 09:30:00 UTC").
- `formatCount` keeps numbers below 10,000 exact and shortens larger numbers ("12.4K").
- `formatNumber` adds thousands separators.

## Error pages

The HTTP error pages (`resources/views/errors/`) load no scripts, no styles of the build and no outside fonts. They use the app font when the build has it, else a system font. The mark in `errors/layout.html` has the same shapes as `AppLogo.tsx`. `errors/layout.html` copies the token values that it needs into an inline `<style>`, with a `prefers-color-scheme: dark` block. `resources/views/app.html` copies `--background` for the first paint. No step generates these copies. If you change one of these tokens in `app.css`, copy the new value into both files in the same commit.

## Banned

- Illustrations, mascots or cartoons in empty states.
- Confetti, bounce or spring animations.
- Gradient fills on a button, a card or text.
- A second icon library.
- A token, an id, a DSN or a count in a proportional font.
- Color as the only signal of a level or a state.
- A raw color in a component. Use a token.
- Real names, real email addresses or real tokens in screenshots. Use `example.com`.
