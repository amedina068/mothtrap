import { read } from './read.js';

export function first(order) {
    return order.alpha.value;
}

export function second(order) {
    return order.beta.value;
}

export function parsed(order) {
    return read(order.first);
}

export function parsedAgain(order) {
    return read(order.second);
}
