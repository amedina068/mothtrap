export function chargeCard(order) {
    if (order.total > 100) {
        throw new Error(`Card declined for order ${order.id}`);
    }
    return order.total;
}

export function totals(orders) {
    return orders.map((order) => chargeCard(order));
}
