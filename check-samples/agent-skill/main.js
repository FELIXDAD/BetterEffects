export function count() { return { items: app.project.numItems }; }
export function square() {
    const comp = app.project.items.addComp("Square", 1080, 1080, 1, 2, 25);
    return { name: comp.name };
}
