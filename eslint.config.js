import eslint from '@eslint/js';
import reactHooks from 'eslint-plugin-react-hooks';
import reactRefresh from 'eslint-plugin-react-refresh';
import globals from 'globals';
import tseslint from 'typescript-eslint';

export default tseslint.config(
    {
        ignores: ['coverage/**', 'dist/**', 'node_modules/**', 'src-tauri/**'],
    },
    eslint.configs.recommended,
    ...tseslint.configs.recommended,
    {
        files: ['**/*.{ts,tsx}'],
        languageOptions: {
            ecmaVersion: 2022,
            globals: globals.browser,
            parserOptions: {
                ecmaFeatures: { jsx: true },
                sourceType: 'module',
            },
        },
        plugins: {
            'react-hooks': reactHooks,
            'react-refresh': reactRefresh,
        },
        rules: {
            'react-hooks/rules-of-hooks': 'error',
            'react-hooks/exhaustive-deps': 'error',
            '@typescript-eslint/consistent-type-imports': ['error', { fixStyle: 'inline-type-imports' }],
            '@typescript-eslint/no-explicit-any': 'error',
            '@typescript-eslint/no-unused-vars': [
                'error',
                { argsIgnorePattern: '^_', caughtErrorsIgnorePattern: '^_' },
            ],
            'no-console': ['warn', { allow: ['warn', 'error'] }],
            'no-restricted-imports': [
                'error',
                {
                    paths: [
                        {
                            name: '@tauri-apps/api/core',
                            importNames: ['invoke'],
                            message: 'Use a typed client from src/api instead of invoking Tauri directly.',
                        },
                    ],
                },
            ],
            'react-refresh/only-export-components': ['warn', { allowConstantExport: true }],
        },
    },
    {
        files: ['src/api/**/*.ts'],
        rules: {
            'no-restricted-imports': 'off',
        },
    },
    {
        files: ['scripts/**/*.{js,mjs}'],
        languageOptions: {
            globals: globals.node,
        },
    },
    {
        files: ['src/**/*Context.tsx'],
        rules: {
            'react-refresh/only-export-components': 'off',
        },
    }
);
