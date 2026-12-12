// organize-imports-ignore: its import order is not the order of import-x/order.
import { defineConfig } from 'eslint/config';
import prettier from 'eslint-config-prettier';
import { createTypeScriptImportResolver } from 'eslint-import-resolver-typescript';
import { importX } from 'eslint-plugin-import-x';
import jsxA11y from 'eslint-plugin-jsx-a11y';
import react from 'eslint-plugin-react';
import reactHooks from 'eslint-plugin-react-hooks';
import reactPackage from 'react/package.json' with { type: 'json' };
import tseslint from 'typescript-eslint';

export default defineConfig(
    {
        ignores: [
            'vendor',
            'node_modules',
            'public',
            'bootstrap/ssr',
            'tailwind.config.js',
            'ingest',
            'resources/js/actions/**',
            'resources/js/routes/**',
            'resources/js/wayfinder/**',
            'resources/js/components/ui/*',
            // The Vue code that Track B has not ported yet. B9 deletes it.
            'resources/js/composables/**',
        ],
    },
    tseslint.configs.recommended,
    {
        files: ['resources/js/**/*.{ts,tsx}'],
        extends: [
            react.configs.flat.recommended,
            react.configs.flat['jsx-runtime'],
            reactHooks.configs.flat.recommended,
            jsxA11y.flatConfigs.recommended,
        ],
        settings: {
            // eslint-plugin-react cannot detect the version on ESLint 10.
            react: {
                version: reactPackage.version,
            },
        },
        rules: {
            'react/prop-types': 'off',
            'react/no-danger': 'error',
            'react-hooks/exhaustive-deps': 'error',
        },
    },
    {
        plugins: {
            'import-x': importX,
        },
        settings: {
            'import-x/resolver-next': [
                createTypeScriptImportResolver({
                    alwaysTryTypes: true,
                    project: './tsconfig.json',
                }),
            ],
        },
        rules: {
            '@typescript-eslint/no-explicit-any': 'off',
            'import-x/order': [
                'error',
                {
                    groups: [
                        'builtin',
                        'external',
                        'internal',
                        'parent',
                        'sibling',
                        'index',
                    ],
                    'newlines-between': 'always',
                    alphabetize: {
                        order: 'asc',
                        caseInsensitive: true,
                    },
                },
            ],
        },
    },
    prettier,
);
