export function openCart(order) {
    return import('./cart.js').then((cart) => cart.total(order));
}
