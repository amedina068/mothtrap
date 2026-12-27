export function total(order) {
    if (order.items === undefined) {
        throw new RangeError('The cart is empty');
    }

    return order.items.length;
}
