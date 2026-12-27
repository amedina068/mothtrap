function part0(a, b) {
    const all = [a, b, 0];

    return all.map((x) => x + all.length).join('-');
}

function part1(a, b) {
    const all = [a, b, 1];

    return all.map((x) => x + all.length).join('-');
}

function part2(a, b) {
    const all = [a, b, 2];

    return all.map((x) => x + all.length).join('-');
}

function part3(a, b) {
    const all = [a, b, 3];

    return all.map((x) => x + all.length).join('-');
}

export const parts = [part0, part1, part2, part3];

export const twice = parts.map((part) => [part, part0, part1, part2, part3]);
