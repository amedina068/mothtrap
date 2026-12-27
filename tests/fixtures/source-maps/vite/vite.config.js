// A plugin that changes a file and gives no map. So Rolldown writes no position for the file.
const noMap = {
    name: 'no-map',
    transform: (code, id) =>
        id.endsWith('/broken.js') ? { code: `/* changed */\n${code}` } : null,
};
const vendor = {
    codeSplitting: { groups: [{ name: 'vendor', test: /label\.js$/ }] },
};

// `npx vite build --mode <name>` makes the folder with this name.
const builds = {
    one: { pages: ['index.html'] },
    two: { pages: ['index.html', 'admin.html'] },
    broken: { pages: ['broken.html'], plugins: [noMap] },
    vendor: { pages: ['shop.html'], output: vendor },
    grown: { pages: ['grown.html'], output: vendor },
    raw: { pages: ['shop.html'], minify: false },
};

export default ({ mode }) => {
    const { pages, plugins, output, minify } = builds[mode];

    return {
        base: '/build/',
        plugins,
        build: {
            assetsDir: '',
            outDir: mode,
            sourcemap: true,
            minify,
            rolldownOptions: { input: pages, output },
        },
    };
};
