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
