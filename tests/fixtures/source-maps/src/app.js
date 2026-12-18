import { totals } from './checkout.js';

function submitOrders(orders) {
    const sums = totals(orders);
    return sums.reduce((sum, value) => sum + value, 0);
}

globalThis.submitOrders = submitOrders;
submitOrders([{ id: 7, total: 250 }]);
