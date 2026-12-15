// Checks the gzip size of each file that `npm run build` writes to
// public/build against a fixed budget in KB (1 KB = 1024 bytes). CI runs it
// after the build.
//
// First numbers, measured by this script in slice B1d (Login and Projects
// index only):
// - entry `app.js`: 119.2 KB
// - largest lazy chunk: 12.3 KB (`routes.js`, the Wayfinder helpers)
// - `app.css`: 21.5 KB (after the design tokens)
//
// Slice B1e added the sidebar. Only the Projects page uses AppLayout, so the
// Projects chunk holds the page and the shell: 39.2 KB.
//
// Slice B1f shows the pages that are not ported yet in the shell. Rolldown
// then moves the shell to its own shared chunk with no manual chunk group:
// `AppLayout.js` 39.4 KB, the Projects page 0.5 KB, `SettingsLayout.js`
// 1.2 KB. A module that every shell page imports can join the shell chunk.
//
// The entry and CSS budgets are these numbers plus 15 percent. Each lazy
// chunk (one page, or code that pages share) has a fixed budget, so a page
// cannot grow without limit either. If a change must go past a budget,
// change the number here in the same pull request and give the reason.
//
// The shared shell chunk (`AppLayout.js`) has its own budget. It holds the
// layout, the sidebar and each component that two or more shell pages use,
// so it grows as pages are ported. On 2026-12-13 it was 39.7 KB with the
// issues, projects, alerts and channels pages. Its budget is 48 KB, so that
// the other page slices fit. A page chunk keeps the 40 KB budget.
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';

export const budgets = {
    entry: 138,
    chunk: 40,
    shell: 48,
    css: 25,
};

/** The shared shell chunk that Rolldown makes for `layouts/AppLayout`. */
function isShell(file) {
    return /(^|\/)AppLayout-[\w-]+\.js$/.test(file);
}

/**
 * Returns one row per JS and CSS file in the Vite manifest, and the rows
 * that are over their budget. `gzipKb` gives the gzip size of a file in KB.
 */
export function checkBundle(manifest, gzipKb, limits = budgets) {
    const rows = new Map();

    for (const chunk of Object.values(manifest)) {
        const kind = chunk.file.endsWith('.css')
            ? 'css'
            : chunk.file.endsWith('.js')
              ? chunk.isEntry
                  ? 'entry'
                  : isShell(chunk.file)
                    ? 'shell'
                    : 'chunk'
              : null;

        if (kind && !rows.has(chunk.file)) {
            rows.set(chunk.file, {
                file: chunk.file,
                kind,
                kb: gzipKb(chunk.file),
                budget: limits[kind],
            });
        }
    }

    const all = [...rows.values()].sort((a, b) => b.kb - a.kb);

    return { rows: all, failures: all.filter((row) => row.kb > row.budget) };
}

function main() {
    const buildDir = path.resolve('public/build');
    let manifest;

    try {
        manifest = JSON.parse(
            readFileSync(path.join(buildDir, 'manifest.json'), 'utf8'),
        );
    } catch {
        console.error(
            'public/build/manifest.json is missing. Run `npm run build` first.',
        );
        process.exit(1);
    }

    const { rows, failures } = checkBundle(
        manifest,
        (file) =>
            gzipSync(readFileSync(path.join(buildDir, file))).length / 1024,
    );

    for (const row of rows) {
        const status = row.kb > row.budget ? 'OVER' : 'ok';
        console.log(
            `${status.padEnd(4)} ${row.kind.padEnd(5)} ${row.kb.toFixed(1).padStart(6)} KB / ${row.budget} KB  ${row.file}`,
        );
    }

    if (failures.length > 0) {
        console.error(
            `\n${failures.length} file(s) are over the gzip budget. See scripts/bundle-size.mjs.`,
        );
        process.exit(1);
    }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
    main();
}
