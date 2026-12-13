# React frontend

The dashboard uses React 19, `@inertiajs/react` v3, TypeScript strict, shadcn/ui on Radix, Tailwind CSS 4, `lucide-react` and Wayfinder. SSR is off.

## Files

- Pages are in `resources/js/pages/**/*.tsx`. `resources/js/app.tsx` loads each page lazily with `import.meta.glob`.
- The shadcn components are in `resources/js/components/ui/*.tsx`. Slice B1a installed every component that the plan needs. Do not change them for one page.
- After slice B2, `components/ui/*` is frozen. Do not run `npx shadcn add` in a later slice.
- Do not overwrite `components/ui/sonner.tsx` or `hooks/use-mobile.ts` with the shadcn version. Both files have intentional changes.
- The `.vue` files are old code that the build does not use. Port a Vue file in its Track B slice, then delete it. Do not import a `.vue` file.

## State

- Inertia props are the only server state. Do not add React Query, SWR, Zustand or Redux.
- Do not copy props into `useState`. The search input and the row selection are the only exceptions.
- The URL owns the filters, the sort, the page and the tag chips. Change them with `router.get(url, {}, { only, preserveState: true, preserveScroll: true, replace: true })`.
- Keep the search input in local state. Sync it from the props only when the URL value is not the last value that the component sent.
- Keep the selection in a `Set` of ids. Remove the ids that are not on the page. Clear the selection when a filter changes.

## Code

- Use named imports from `lucide-react`.
- Import the routes from `@/routes` or `@/actions` (Wayfinder). Do not write URLs by hand.
- Do not use `dangerouslySetInnerHTML`. The ESLint rule `react/no-danger` stops it.
- Show event data as text. Make a link from event data only when its scheme is `http` or `https`.
- Obey `react-hooks/exhaustive-deps`. It is an error, not a warning.
- Use the tokens of `resources/css/app.css`. Do not write raw colors.

## Accessibility and copy

- Each page has one `h1` and the landmarks `header`, `nav` and `main`.
- Give each input a label. Connect each field error to its input with `aria-describedby`, and set `aria-invalid`.
- Every action works with the keyboard. The focus ring is visible.
- Disable a button while its request runs, and show a spinner in it.
- Use sentence case. Do not use an em dash. A button label is a verb and an object.
- A page works at 360, 768 and 1280 px with no horizontal scroll. Code blocks are the only exception.

## Checks

Before you finish a frontend change, run these commands:

```bash
npm run check
npm run build
npm run check:bundle
```

`npm run check` runs the types, the lint, the format, the color contrast and the Vitest unit tests. Test hooks and logic with Vitest and Testing Library. Do not write snapshot tests of markup. Give each prop of a shared component a render test, for example `asChild` and `loading` of `Button`.
