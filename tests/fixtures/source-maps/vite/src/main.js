import { label } from './label.js';

document.title = label('Shop');

export function openCart(order) {
    return import('./cart.js').then((cart) => cart.total(order));
}

window.openCart = openCart;
