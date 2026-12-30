// ESLint flat config: guards the vanilla ES modules under web/ (no bundler, no framework).
// Run with: npm run lint   (or: npx eslint web)
const BROWSER_GLOBALS = {
  window: 'readonly', document: 'readonly', navigator: 'readonly', location: 'readonly', history: 'readonly',
  localStorage: 'readonly', sessionStorage: 'readonly', console: 'readonly',
  setTimeout: 'readonly', clearTimeout: 'readonly', setInterval: 'readonly', clearInterval: 'readonly',
  requestAnimationFrame: 'readonly', cancelAnimationFrame: 'readonly', queueMicrotask: 'readonly',
  fetch: 'readonly', AbortController: 'readonly', URL: 'readonly', URLSearchParams: 'readonly',
  Image: 'readonly', Event: 'readonly', CustomEvent: 'readonly', CSS: 'readonly', performance: 'readonly',
  HTMLElement: 'readonly', Element: 'readonly', Node: 'readonly',
  HTMLSelectElement: 'readonly', HTMLImageElement: 'readonly', HTMLInputElement: 'readonly', HTMLButtonElement: 'readonly',
};

export default [
  {
    files: ['web/*.js'],
    languageOptions: {
      ecmaVersion: 2023,
      sourceType: 'module',
      globals: BROWSER_GLOBALS,
    },
    rules: {
      'no-undef': 'error',
      'no-unused-vars': ['warn', { args: 'none', caughtErrors: 'none', varsIgnorePattern: '^_' }],
      'no-const-assign': 'error',
      'no-dupe-keys': 'error',
      'no-dupe-args': 'error',
      'no-redeclare': 'error',
      'no-unreachable': 'error',
      'no-cond-assign': 'error',
      'no-self-assign': 'error',
      'no-func-assign': 'error',
      'no-import-assign': 'error',
      'no-shadow-restricted-names': 'error',
    },
  },
];
