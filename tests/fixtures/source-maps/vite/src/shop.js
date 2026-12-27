import { label } from './label.js';

export function openCart(order) {
    return import('./cart.js').then((cart) => cart.total(order));
}

export function openEmptyCart() {
    return import('./cart.js').then((cart) => cart.total({}));
}

document.title = label('Shop');
Object.assign(window, { openCart, openEmptyCart });
