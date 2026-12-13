{{--
    The layout of the HTTP error pages. It loads no build assets and no
    outside fonts, so it renders also when the frontend build is missing.
    The colors copy the tokens of resources/css/app.css. If you change a
    token there, change it here too.
--}}
<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <meta name="robots" content="noindex">
    <title>@yield('code') · @yield('title') · rustybar</title>
    <link rel="icon" href="/favicon.svg" type="image/svg+xml">
    <style>
        :root {
            color-scheme: light dark;
            --background: oklch(1 0 0);
            --surface: oklch(1 0 0);
            --foreground: oklch(0.21 0.02 260);
            --muted: oklch(0.967 0.004 260);
            --muted-foreground: oklch(0.52 0.022 260);
            --border: oklch(0.21 0.02 260 / 0.1);
            --primary: oklch(0.52 0.2 288);
            --primary-foreground: oklch(1 0 0);
            --radius: 10px;
            --font-sans: 'Instrument Sans', ui-sans-serif, system-ui, sans-serif;
            --font-mono: ui-monospace, 'SF Mono', 'JetBrains Mono', Menlo, Consolas, monospace;
        }

        @media (prefers-color-scheme: dark) {
            :root {
                --background: oklch(0.17 0.012 260);
                --surface: oklch(0.205 0.014 260);
                --foreground: oklch(0.985 0.002 260);
                --muted: oklch(0.24 0.014 260);
                --muted-foreground: oklch(0.71 0.018 260);
                --border: oklch(1 0 0 / 0.1);
                --primary: oklch(0.75 0.14 288);
                --primary-foreground: oklch(0.15 0.016 260);
            }
        }

        * { box-sizing: border-box; }

        body {
            margin: 0;
            min-height: 100vh;
            display: flex;
            align-items: center;
            justify-content: center;
            padding: 24px 16px;
            background: var(--background);
            color: var(--foreground);
            font-family: var(--font-sans);
            line-height: 1.5;
            -webkit-font-smoothing: antialiased;
        }

        main {
            width: 100%;
            max-width: 460px;
            padding: 32px;
            background: var(--surface);
            border: 1px solid var(--border);
            border-radius: var(--radius);
        }

        .brand {
            display: flex;
            align-items: center;
            gap: 8px;
            margin-bottom: 28px;
            color: var(--foreground);
            font-size: 14px;
            font-weight: 600;
        }

        .brand-mark {
            display: inline-flex;
            align-items: center;
            justify-content: center;
            width: 22px;
            height: 22px;
            border-radius: 6px;
            background: var(--primary);
            color: var(--primary-foreground);
            font-family: var(--font-mono);
            font-size: 12px;
            font-weight: 700;
        }

        .code {
            margin: 0 0 4px;
            color: var(--muted-foreground);
            font-family: var(--font-mono);
            font-size: 13px;
        }

        h1 { margin: 0 0 8px; font-size: 22px; font-weight: 600; line-height: 1.3; }

        p { margin: 0 0 12px; color: var(--muted-foreground); font-size: 15px; }

        code {
            padding: 1px 5px;
            background: var(--muted);
            border-radius: 4px;
            color: var(--foreground);
            font-family: var(--font-mono);
            font-size: 13px;
            overflow-wrap: anywhere;
        }

        .action {
            display: inline-block;
            margin-top: 12px;
            padding: 8px 14px;
            background: var(--primary);
            border-radius: 6px;
            color: var(--primary-foreground);
            font-size: 14px;
            font-weight: 600;
            text-decoration: none;
        }

        .action:focus-visible { outline: 2px solid var(--muted-foreground); outline-offset: 2px; }
    </style>
</head>
<body>
    <main>
        <div class="brand">
            <span class="brand-mark" aria-hidden="true">r</span>
            <span>rustybar</span>
        </div>
        <p class="code">Error @yield('code')</p>
        <h1>@yield('title')</h1>
        @yield('message')
    </main>
</body>
</html>
