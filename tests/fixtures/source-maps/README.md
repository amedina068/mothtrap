# Source map fixtures

A small minified bundle and its source map. The ingest tests upload the map and send the stack of the bundle.

- `src/`: the original files.
- `dist/app-3f9c2a1b.js`: the minified bundle (IIFE).
- `dist/app-3f9c2a1b.js.map`: its source map, with `sourcesContent`.
- `stack.txt`: the stack of the bundle in Node. The path of the folder is `~/` in the file.

The files were built one time with rolldown 1.4.0, the bundler of Vite 8. To build them again, run these commands from the repository root:

```bash
npx rolldown tests/fixtures/source-maps/src/app.js --format iife --minify --sourcemap \
  -o tests/fixtures/source-maps/dist/app-3f9c2a1b.js
node tests/fixtures/source-maps/dist/app-3f9c2a1b.js 2>&1 | grep "at \|^Error" > tests/fixtures/source-maps/stack.txt
```

Then replace the folder path in `stack.txt` with `~/`. A new build can change the positions in `stack.txt`. If it changes them, change the positions in the tests too.

## Six builds of one app

`vite/` has six real builds with Vite 8.4.6 (rolldown 1.6.0). The function `openCart` loads `cart.js` with `import()`, and `cart.js` throws an error.

- `one/`: one page. The code that Vite puts around `import()` is in the file of the page. The map has this position, with no source.
- `two/`: two pages use `import()`. The same code is in its own file, `preload-helper-Cz78mqem.js`. Vite makes no map for this file.
- `broken/`: a plugin changes `broken.js` and gives no map. Rolldown warns with `SOURCEMAP_BROKEN` and writes no position for this file. A lookup of its functions gives the position of the code of Vite before them.
- `vendor/`: a part of the app is in its own file, and two functions use `import()`. The code of Vite is before the first position of the map.
- `grown/`: the app of `vendor/` with more code, so the minifier gives other names to the code of Vite.
- `raw/`: the app of `vendor/` with `minify: false`. The lines of the code of Vite have no position in the map.
- `stacks.txt`: the stacks of the errors in Chromium for each build, with the host of the shop. For `broken/`, it names the function that the page calls. The last three builds also have the stacks of Firefox, with no frames of the test tool.

To build them again, run `npx vite build --mode one` in `tests/fixtures/source-maps/vite`. Do the same with the other modes. Then remove the HTML files from the six folders. If the positions change, change them in `stacks.txt` and in the tests.
