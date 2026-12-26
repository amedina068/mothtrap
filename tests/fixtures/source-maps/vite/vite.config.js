// `--mode one` builds one page. `--mode two` builds two pages.
export default ({ mode }) => ({
    base: '/build/',
    build: {
        assetsDir: '',
        outDir: mode,
        sourcemap: true,
        rollupOptions: {
            input: mode === 'two' ? ['index.html', 'admin.html'] : ['index.html'],
        },
    },
});
