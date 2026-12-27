const pages = {
    one: ['index.html'],
    two: ['index.html', 'admin.html'],
    broken: ['broken.html'],
};

// A plugin that changes a file and gives no map. So Rolldown writes no position for the file.
const noMap = {
    name: 'no-map',
    transform: (code, id) =>
        id.endsWith('/broken.js') ? { code: `/* changed */\n${code}` } : null,
};

// `--mode one` builds one page. `--mode two` builds two pages. `--mode broken` has a file with no map.
export default ({ mode }) => ({
    base: '/build/',
    plugins: mode === 'broken' ? [noMap] : [],
    build: {
        assetsDir: '',
        outDir: mode,
        sourcemap: true,
        rollupOptions: { input: pages[mode] },
    },
});
