import('./label.js').then((module) => {
    document.title = module.label('Admin');
});
