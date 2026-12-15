#!/usr/bin/env node
// Reads the color tokens in resources/css/app.css and measures the WCAG 2
// contrast ratio of each pair below, in the light and the dark theme.
// Text pairs need 4.5:1 (AA). The focus ring needs 3:1 (non-text contrast).
// Usage: node scripts/check-contrast.mjs [--markdown]
import { readFileSync } from 'node:fs';

const TEXT = 4.5;
const UI = 3;

// [foreground, background, minimum]. A background "x/10" is the token x at
// 10 percent opacity on --background, like the Tailwind class bg-x/10.
const pairs = [
    ['foreground', 'background', TEXT],
    ['foreground', 'muted', TEXT],
    ['card-foreground', 'card', TEXT],
    ['popover-foreground', 'popover', TEXT],
    ['body', 'background', TEXT],
    ['body', 'card', TEXT],
    ['muted-foreground', 'background', TEXT],
    ['muted-foreground', 'card', TEXT],
    ['muted-foreground', 'muted', TEXT],
    ['muted-foreground', 'sidebar', TEXT],
    ['muted-foreground', 'sidebar-accent', TEXT],
    ['primary', 'background', TEXT],
    ['primary-foreground', 'primary', TEXT],
    ['secondary-foreground', 'secondary', TEXT],
    ['accent-foreground', 'accent', TEXT],
    ['sidebar-foreground', 'sidebar', TEXT],
    ['sidebar-accent-foreground', 'sidebar-accent', TEXT],
    ['sidebar-primary-foreground', 'sidebar-primary', TEXT],
    ['destructive-foreground', 'destructive', TEXT],
    ...['destructive', 'success', 'warning', 'info'].flatMap((state) => [
        [state, 'background', TEXT],
        [state, `${state}/10`, TEXT],
    ]),
    ['ring', 'background', UI],
    ['ring', 'card', UI],
    ['ring', 'sidebar', UI],
    ['ring', 'popover', UI],
];

function block(css, selector) {
    const start = css.indexOf(`\n${selector} {`);

    if (start === -1) {
        throw new Error(`The selector "${selector}" is not in app.css.`);
    }

    const body = css.slice(start, css.indexOf('\n}', start));
    const tokens = {};

    for (const [, name, value] of body.matchAll(/--([\w-]+):\s*([^;]+);/g)) {
        tokens[name] = value.trim();
    }

    return tokens;
}

function resolve(tokens, name, depth = 0) {
    const value = tokens[name];

    if (value === undefined || depth > 10) {
        throw new Error(`The token --${name} is not defined.`);
    }

    const ref = value.match(/^var\(--([\w-]+)\)$/);

    return ref ? resolve(tokens, ref[1], depth + 1) : value;
}

// oklch(L C H [/ A]) to gamma-encoded sRGB in 0..1, clamped to the gamut.
function oklchToRgb(value) {
    const match = value.match(
        /^oklch\(\s*([\d.]+)(%?)\s+([\d.]+)\s+([\d.]+)\s*(?:\/\s*([\d.]+)(%?))?\s*\)$/,
    );

    if (!match) {
        throw new Error(`"${value}" is not an oklch() color.`);
    }

    const l = Number(match[1]) / (match[2] ? 100 : 1);
    const c = Number(match[3]);
    const h = (Number(match[4]) * Math.PI) / 180;
    const alpha =
        match[5] === undefined ? 1 : Number(match[5]) / (match[6] ? 100 : 1);
    const a = c * Math.cos(h);
    const b = c * Math.sin(h);
    const lc = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
    const mc = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
    const sc = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
    const linear = [
        4.0767416621 * lc - 3.3077115913 * mc + 0.2309699292 * sc,
        -1.2684380046 * lc + 2.6097574011 * mc - 0.3413193965 * sc,
        -0.0041960863 * lc - 0.7034186147 * mc + 1.707614701 * sc,
    ];
    const rgb = linear.map((v) => {
        const x = Math.min(1, Math.max(0, v));

        return x <= 0.0031308 ? 12.92 * x : 1.055 * x ** (1 / 2.4) - 0.055;
    });

    return { rgb, alpha };
}

function over(top, bottom) {
    return top.rgb.map((v, i) => v * top.alpha + bottom[i] * (1 - top.alpha));
}

function luminance(rgb) {
    const [r, g, b] = rgb.map((v) =>
        v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4,
    );

    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function color(tokens, name) {
    const page = oklchToRgb(resolve(tokens, 'background')).rgb;
    const [token, percent] = name.split('/');
    const parsed = oklchToRgb(resolve(tokens, token));

    if (percent) {
        parsed.alpha *= Number(percent) / 100;
    }

    return over(parsed, page);
}

function ratio(tokens, fg, bg) {
    const back = color(tokens, bg);
    const fore = oklchToRgb(resolve(tokens, fg));
    const [l1, l2] = [luminance(over(fore, back)), luminance(back)].sort(
        (x, y) => y - x,
    );

    return (l1 + 0.05) / (l2 + 0.05);
}

const css = readFileSync(
    new URL('../resources/css/app.css', import.meta.url),
    'utf8',
);
const light = block(css, ':root');
const themes = { light, dark: { ...light, ...block(css, '.dark') } };
const markdown = process.argv.includes('--markdown');
let failures = 0;

if (markdown) {
    console.log('| Foreground | Background | Minimum | Light | Dark |');
    console.log('|---|---|---|---|---|');
}

for (const [fg, bg, min] of pairs) {
    const results = Object.entries(themes).map(([theme, tokens]) => {
        let value = 0;

        try {
            value = ratio(tokens, fg, bg);
        } catch (error) {
            console.error(`FAIL ${theme}: ${error.message}`);
        }

        if (value < min) {
            failures++;
            console.error(
                `FAIL ${theme}: --${fg} on --${bg} is ${value.toFixed(2)}:1, the minimum is ${min}:1.`,
            );
        }

        return value.toFixed(2);
    });

    if (markdown) {
        console.log(
            `| \`--${fg}\` | \`--${bg}\` | ${min}:1 | ${results[0]}:1 | ${results[1]}:1 |`,
        );
    }
}

if (failures > 0) {
    console.error(`${failures} contrast checks failed.`);
    process.exit(1);
}

console.error(`All ${pairs.length * 2} contrast checks passed.`);
